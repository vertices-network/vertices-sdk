"""Flash or attach to a C6 and start the local, read-only Zenoh viewer."""
import argparse
import ipaddress
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import time

import serial

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "c6"
ELF = TARGET / "riscv32imac-unknown-none-elf/release/vertices-c6"
SUBSCRIBER = TARGET / "debug/vertices-live-zenoh"
PIN = ROOT / "tests/fixtures/device.cbor"


def flash(port, image=None, *, partitions=None):
    image = image or ELF
    command = shutil.which("espflash")
    if not command:
        raise ValueError("Run inside nix develop for espflash.")
    if not image.is_file():
        raise ValueError("Run just board c6 build before flashing.")
    options = ["--skip-update-check", "--non-interactive", "--chip", "esp32c6", "--port", port]
    if partitions is not None:
        options.extend(["--partition-table", str(partitions)])
    print("Writing C6 demo firmware…", flush=True)
    subprocess.run([command, "flash", *options, "--flash-size", "4mb", str(image)], check=True)


def read_line(link):
    # Escape control characters from the device before printing to the terminal.
    line = link.read_until(b"\n", 256).strip()
    if line:
        text = "".join(chr(c) if 32 <= c < 127 else f"\\x{c:02x}" for c in line)
        print(text, flush=True)
    return line


DISCOVERY = ("255.255.255.255", 7448)


def endpoint(address):
    ip = ipaddress.IPv4Address(address)
    if ip.is_unspecified or ip.is_multicast or ip.is_loopback or ip.is_reserved:
        raise ValueError("Expected the board's unicast Wi-Fi address.")
    return f"{ip}:7447"


def discover(timeout=90):
    # Discovery locates a single demo node. The Rust verifier still pins enrollment.
    print("Looking for a Pico on the local Wi-Fi network…", flush=True)
    start = time.monotonic()
    waiting = None
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        while (now := time.monotonic()) < start + timeout:
            token = os.urandom(8)
            sock.sendto(b"VTX-C6/1?" + token, DISCOVERY)
            until = min(now + 2, start + timeout)
            while (remaining := until - time.monotonic()) > 0:
                sock.settimeout(remaining)
                try:
                    data, (host, port) = sock.recvfrom(64)
                except TimeoutError:
                    break
                if port != DISCOVERY[1]:
                    continue
                if data == b"VTX-C6/1+" + token:
                    return endpoint(host)
                if data == b"VTX-C6/1~" + token:
                    waiting = host
            elapsed = int(time.monotonic() - start)
            state = f"Pico at {waiting} waiting for SNTP" if waiting else "Waiting for a Pico"
            print(f"[{elapsed}s] {state}…", flush=True)
    if waiting:
        raise ValueError(f"Pico at {waiting} has no time sync. Check DNS and UDP 123, then retry c6-attach.")
    raise ValueError("No Pico discovered. Check Wi-Fi and UDP 7448 or run just board c6 attach <board-ip>.")


def open_port(port):
    # Opening with pyserial's default asserted DTR/RTS can change the C6 boot state.
    link = serial.Serial(port=None, baudrate=115200, timeout=1, write_timeout=3, exclusive=True)
    link.dtr = link.rts = False
    link.port = port
    deadline = time.monotonic() + 12
    while True:
        try:
            link.open()
            return link
        except serial.SerialException:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.3)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port")
    parser.add_argument("--address", default="auto", help="Pico IPv4 address or auto for LAN discovery")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--flash", action="store_true")
    mode.add_argument("--logs", action="store_true", help="read serial logs")
    args = parser.parse_args()
    if bool(args.port) != (args.flash or args.logs):
        parser.error("--port is only required for --flash or --logs")
    if args.flash:
        flash(args.port)
        return
    if args.logs:
        with open_port(args.port) as link:
            print("Listening at 115200 baud. Press Ctrl+C to exit.", flush=True)
            try:
                while True:
                    read_line(link)
            except KeyboardInterrupt:
                return
    if not SUBSCRIBER.is_file():
        raise ValueError("Build the subscriber with just board c6 attach first.")
    target = discover() if args.address == "auto" else endpoint(args.address)
    print(f"Subscribing to the C6 at {target}", flush=True)
    os.execv(sys.executable, [sys.executable, "-B", str(ROOT / "demos/live/serve.py"),
                             str(SUBSCRIBER), "--port", "8767", "--zenoh", target, str(PIN)])


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError, serial.SerialException) as exc:
        sys.exit(str(exc))
