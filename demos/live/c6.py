"""Flash or attach to a C6 and start the local, read-only Zenoh viewer."""
import argparse
import ipaddress
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

import serial

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "c6"
ELF = TARGET / "riscv32imac-unknown-none-elf/release/vertices-c6"
SUBSCRIBER = TARGET / "debug/vertices-live-zenoh"
PIN = ROOT / "tests/fixtures/device.cbor"


def flash(port):
    command = shutil.which("espflash")
    if not command:
        raise ValueError("Run inside nix develop for espflash.")
    if not ELF.is_file():
        raise ValueError("Run just c6-build before flashing.")
    options = ["--skip-update-check", "--non-interactive", "--chip", "esp32c6", "--port", port]
    print("Writing C6 demo firmware…", flush=True)
    subprocess.run([command, "flash", *options, "--flash-size", "4mb", str(ELF)], check=True)


def read_line(link):
    # Escape control characters from the device before printing to the terminal.
    line = link.read_until(b"\n", 256).strip()
    if line:
        text = "".join(chr(c) if 32 <= c < 127 else f"\\x{c:02x}" for c in line)
        print(text, flush=True)
    return line


def sync_clock(link, timeout=90):
    start = time.monotonic()
    print("Listening for the C6 clock request or IP address…", flush=True)
    attempts = resets = 0
    received = synced = associated = False
    next_update = 5
    while (elapsed := time.monotonic() - start) < timeout:
        if elapsed >= next_update:
            if not received:
                state = "No serial data. Tap RESET once with BOOT released."
            elif not (attempts or synced):
                state = "Waiting for CLOCK or IP."
            elif not synced and attempts:
                state = "Waiting for clock confirmation or IP."
            elif not associated:
                state = "Waiting for a Wi-Fi address."
            else:
                state = "Waiting for DHCP."
            print(f"[{elapsed:.0f}s] {state}", flush=True)
            next_update = elapsed + 5
        if not (attempts or synced) and elapsed >= 15:
            problem = "No CLOCK or IP from the firmware" if received else "No serial data"
            raise ValueError(f"{problem}. Check the native USB port, close other monitors "
                             "and retry just c6-attach with BOOT released.")
        line = read_line(link)
        if not line:
            continue
        received = True
        if line.startswith(b"rst:"):
            resets += 1
            if resets >= 3:
                raise ValueError("Repeated C6 resets. Check the reset reasons above.")
            attempts = 0
            synced = associated = False
        if b"waiting for download" in line.lower():
            raise ValueError("C6 is in download mode. Release BOOT, tap RESET and retry just c6-attach.")
        if line == b"VERTICES-C6 READY 1":
            raise ValueError("Older firmware detected. Reflash with just c6-live.")
        if line == b"VERTICES-C6 CLOCK":
            attempts += 1
            if attempts > 5:
                raise ValueError("C6 did not accept the USB clock. Close other serial monitors.")
            link.write(f"TIME {int(time.time())}\n".encode())
            print("Sent Unix time over USB.", flush=True)
        elif line == b"VERTICES-C6 CLOCK SYNCED" or line.startswith(b"VERTICES-C6 READING "):
            synced = True
        elif line.startswith(b"VERTICES-C6 IP "):
            addr = ipaddress.IPv4Address(line.split()[-1].decode("ascii"))
            if addr.is_unspecified or addr.is_multicast or addr.is_loopback:
                raise ValueError("Expected the board's unicast Wi-Fi address.")
            return f"{addr}:7447"
        elif line.startswith(b"VERTICES-C6 PANIC"):
            raise ValueError("Firmware panic. See the C6 log above.")
        elif line == b"VERTICES-C6 ASSOCIATED":
            associated = True
        elif line in (b"VERTICES-C6 RETRY", b"VERTICES-C6 DISCONNECTED"):
            associated = False
    if not synced:
        raise ValueError("USB clock sync timed out. Check the native USB port and retry just c6-attach.")
    if associated:
        raise ValueError("Wi-Fi associated but no IP address received. Check DHCP.")
    raise ValueError("No Wi-Fi address after clock sync. Check 2.4 GHz WPA2 settings and DHCP.")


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


def attach(port):
    # A reset can remove the USB device while the launcher is already reading.
    # Reopen the same port once. Never reset a running node or repeat the flash.
    for attempt in range(2):
        with open_port(port) as link:
            try:
                return sync_clock(link)
            except serial.SerialException:
                if attempt:
                    raise
                print(f"USB disconnected. Reopening {port}…", flush=True)
        time.sleep(0.3)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", required=True)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--flash", action="store_true")
    mode.add_argument("--logs", action="store_true", help="read serial logs without sending time")
    args = parser.parse_args()
    if args.logs:
        with open_port(args.port) as link:
            print("Listening at 115200 baud. Press Ctrl+C to exit.", flush=True)
            try:
                while True:
                    read_line(link)
            except KeyboardInterrupt:
                return
    if not SUBSCRIBER.is_file():
        raise ValueError("Build the subscriber with just c6-live first.")
    if args.flash:
        flash(args.port)
    endpoint = attach(args.port)
    print(f"Subscribing to the C6 at {endpoint}", flush=True)
    os.execv(sys.executable, [sys.executable, "-B", str(ROOT / "demos/live/serve.py"),
                             str(SUBSCRIBER), "--port", "8767", "--zenoh", endpoint, str(PIN)])


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError, serial.SerialException) as exc:
        sys.exit(str(exc))
