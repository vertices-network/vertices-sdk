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


def sync_clock(link, timeout=90):
    deadline = time.monotonic() + timeout
    print("Waiting for C6 startup or a DHCP address…", flush=True)
    attempts = 0
    while time.monotonic() < deadline:
        line = link.read_until(b"\n", 256).strip()
        if line == b"VERTICES-C6 READY 1":
            raise ValueError("Older firmware detected. Reflash with just c6-live.")
        if line == b"VERTICES-C6 CLOCK":
            attempts += 1
            if attempts > 5:
                raise ValueError("C6 did not accept the USB clock. Check the firmware and port.")
            link.write(f"TIME {int(time.time())}\n".encode())
            print("Sent Unix time over USB.", flush=True)
        elif line.startswith(b"VERTICES-C6 IP "):
            addr = ipaddress.IPv4Address(line.split()[-1].decode("ascii"))
            if addr.is_unspecified or addr.is_multicast or addr.is_loopback:
                raise ValueError("Expected the board's unicast Wi-Fi address.")
            return f"{addr}:7447"
        elif line.startswith(b"VERTICES-C6 PANIC"):
            raise ValueError("Firmware panic. Inspect the USB console.")
        elif line == b"VERTICES-C6 ASSOCIATED":
            print("Wi-Fi associated. Waiting for DHCP…", flush=True)
        elif line == b"VERTICES-C6 RETRY":
            print("Wi-Fi association failed. Retrying…", flush=True)
    raise ValueError("Timed out. Check the native USB port, 2.4 GHz WPA2 settings and DHCP.")


def attach(port):
    # Allow for USB re-enumeration after espflash resets the chip.
    deadline = time.monotonic() + 12
    while True:
        try:
            link = serial.Serial(port, 115200, timeout=1, write_timeout=3)
            break
        except serial.SerialException:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.3)
    with link:
        return sync_clock(link)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", required=True)
    parser.add_argument("--flash", action="store_true")
    args = parser.parse_args()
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
