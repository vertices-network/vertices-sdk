"""Exercise the same journal firmware over native USB or CI pipes.

Use --nor for onboard persistence. Otherwise the bench emulates device storage.
The device alone builds batches, signs, validates ACKs and advances its cursor.
The receiver uses a separate directory and only sees the uploaded records.
"""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import select
import struct
import subprocess
import tempfile
import time

from serial.tools import list_ports

import c6
from serve import Receiver


def save(path, data):
    tmp = path.with_suffix(".tmp")
    with tmp.open("wb") as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())
    tmp.replace(path)
    fd = os.open(path.parent, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def storage(folder, op, index, body):
    """The cursor is a compare-and-swap. No implicit initialization on restart."""
    cursor = folder / "cursor"
    slot = folder / f"slot-{index}"
    evidence = folder / "evidence"
    if op == b"i" and len(body) == 84 and not cursor.exists():
        save(cursor, body)
    elif op == b"c":
        return cursor.read_bytes()
    elif op == b"a" and len(body) == 168 and cursor.read_bytes() == body[:84]:
        save(cursor, body[84:])
    elif op == b"r" and index < 8:
        return slot.read_bytes()
    elif op == b"w" and index < 8 and len(body) == 256:
        save(slot, body)
    elif op == b"s":
        save(evidence, body)
    elif op == b"e":
        data = evidence.read_bytes()
        if len(data) != int.from_bytes(body, "big"):
            raise ValueError("Stored evidence length mismatch")
        return data
    else:
        raise ValueError(f"Unexpected storage request {op!r} or stale cursor")
    return b""


@contextmanager
def connection(args, fresh):
    if args.native:
        proc = subprocess.Popen([args.native], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                bufsize=0)
        try:
            yield proc.stdout, proc.stdin
            if proc.wait(timeout=5) != (75 if fresh else 0):
                raise RuntimeError("Unexpected device exit")
        finally:
            proc.kill()
            proc.wait()
            proc.stdin.close()
            proc.stdout.close()
    else:
        # USB may disappear momentarily across a software reset.
        time.sleep(1)
        with c6.open_port(args.port) as port:
            yield port, port


def read(stream, size, timeout=10):
    data = bytearray()
    deadline = time.monotonic() + timeout
    while len(data) < size:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([stream], [], [], remaining)[0]:
            raise TimeoutError("No complete reply from C6 delivery firmware")
        part = os.read(stream.fileno(), size - len(data))
        if not part:
            raise EOFError("Device disconnected")
        data.extend(part)
    return bytes(data)


def ready(rx, tx, nor=False):
    marker = b"VX-NOR\n" if nor else b"VX-READY\n"
    # ROM logs can precede the firmware marker.
    for _ in range(10):
        tx.write(b"?")
        line = bytearray()
        deadline = time.monotonic() + 1
        while time.monotonic() < deadline:
            try:
                line += read(rx, 1, deadline - time.monotonic())
            except TimeoutError:
                break
            if line.endswith(marker):
                return
    raise TimeoutError("C6 did not enter USB delivery mode")


def usb_identity(port):
    for dev in list_ports.comports():
        if dev.device == port and (dev.vid, dev.pid) == (0x303A, 0x1001) and dev.serial_number:
            return dev.serial_number
    raise ValueError("Expected the C6 native USB Serial/JTAG port with a serial number")


def power_cycle(serial):
    print("Stored 1–8. ACK withheld. Disconnect USB power now, wait 5 seconds, then reconnect.", flush=True)
    disconnected = False
    while True:
        matches = [dev.device for dev in list_ports.comports()
                   if (dev.vid, dev.pid, dev.serial_number) == (0x303A, 0x1001, serial)]
        if not matches and not disconnected:
            print("USB disconnected. Waiting for the same C6…", flush=True)
            disconnected = True
        if disconnected and len(matches) == 1:
            return matches[0]
        time.sleep(0.25)


def frame(rx):
    magic, op, index, size = struct.unpack(">4scBH", read(rx, 8))
    if magic != b"VX01" or size > 4096:
        raise ValueError("Invalid USB frame")
    body = read(rx, size)
    if op == b"X":
        raise ValueError(f"Device refused recovery: {body!r}")
    return op, index, body


def run(args, folder):
    device = folder / "device"
    if not args.nor:
        device.mkdir()
    original = None
    power_on = False
    for fresh in (True, False):
        receiver = Receiver(args.binary, folder, fresh)
        try:
            if receiver.next != (1 if fresh else 9):
                raise ValueError("Receiver lost its committed range")
            with connection(args, fresh) as (rx, tx):
                ready(rx, tx, args.nor)
                tx.write(b"I" if fresh else b"O")
                if args.nor and not fresh:
                    op, index, reason = frame(rx)
                    if op != b"B" or index or len(reason) != 2:
                        raise ValueError("Missing reset cause")
                    print(f"Reopened NOR journal, C6 reset cause 0x{reason[0]:02x}", flush=True)
                    power_on = reason[1] == 1
                    if power_on:
                        print("C6 recorded power-on with the sealed batch pending.", flush=True)
                    tx.write(b"+")
                rows = []
                retries = 0
                while True:
                    op, index, body = frame(rx)
                    reply = b""
                    if op == b"D":
                        seq, stamp, n = struct.unpack(">QQB", body[:17])
                        if index != len(rows) or seq != index + 1 or index >= 8:
                            raise ValueError("Unexpected reading sequence")
                        rows.append(dict(seq=seq, time=stamp, payload=body[17:17+n].decode(),
                                         uri=body[17+n:].decode()))
                    elif op == b"U":
                        upload = dict(rows=rows, evidence=body.hex())
                        if len(rows) != 8 or (not fresh and upload != original):
                            raise ValueError("Recovered upload differs from first delivery")
                        result = receiver.send(upload)
                        if result["event"] != "sealed" or result["duplicate"] != (not fresh):
                            raise ValueError("Receiver failed verification or duplicate detection")
                        if fresh:
                            original = upload
                            if args.nor != "power":
                                print("Stored 1–8. Dropping ACK and resetting both endpoints.", flush=True)
                                tx.write(b"!")
                            break
                        # First return an invalid signature. Only a second identical
                        # retry is eligible to receive the actual signed receipt.
                        retries += 1
                        if retries > 2:
                            raise ValueError("Device rejected the receiver signature")
                        reply = bytes(64) if retries == 1 else bytes.fromhex(result["ack"])
                        rows = []
                    elif op == b"N":
                        if retries != 2 or int.from_bytes(body, "big") != 9:
                            raise ValueError("Device advanced before a valid ACK")
                        tx.write(b"+")
                        break
                    elif args.nor:
                        raise ValueError(f"Unexpected operation in NOR mode: {op!r}")
                    else:
                        reply = storage(device, op, index, body)
                    tx.write(b"+" + reply)
        finally:
            receiver.stop()
        if fresh and args.nor == "power":
            args.port = power_cycle(args.serial)
    if args.nor:
        # The C6 resets again after reporting N. Check the persisted state on a new boot.
        with connection(args, False) as (rx, tx):
            ready(rx, tx, True)
            tx.write(b"V")
            if frame(rx) != (b"Q", 0, (9).to_bytes(8, "big")):
                raise ValueError("Device did not persist the acknowledgement")
            tx.write(b"+")
            print("Reboot confirmed empty journal at sequence 9.")
    else:
        first, count, evidence_len = struct.unpack(">QHH", (device / "cursor").read_bytes()[16:28])
        if (first, count, evidence_len) != (9, 0, 0):
            raise ValueError("Device did not persist the acknowledgement")
    if len(list((folder / "archive").glob("*.batch"))) != 1:
        raise ValueError("Expected one durable batch")
    if args.nor == "power" and not power_on:
        raise ValueError("Delivery recovered but the C6 did not record power-on while pending")
    print("Verified identical retries, rejected forged ACK, next sequence 9.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", help="Path to the POSIX receiver")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--native", help="Path to host build of the C6 fixture")
    mode.add_argument("--port", help="Flash and exercise an ESP32-C6 over native USB")
    parser.add_argument("--nor", choices=["reset", "power"], help="Use onboard flash and replace the partition table")
    args = parser.parse_args()
    if args.nor and not args.port:
        parser.error("--nor requires --port")
    if args.port:
        partitions = None
        if args.nor:
            args.serial = usb_identity(args.port)
            partitions = c6.ROOT / "platforms/embassy/esp32-c6-pico/nor.csv"
        c6.flash(args.port, c6.ELF.with_name("c6-delivery"), partitions=partitions)
    if args.nor:
        print(f"C6 onboard NOR fixture ({args.nor})", flush=True)
    else:
        print("Native CI simulation" if args.native else "C6 USB fixture with host-backed storage")
    with tempfile.TemporaryDirectory() as folder:
        run(args, Path(folder))
