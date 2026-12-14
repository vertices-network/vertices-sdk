#!/usr/bin/env python3
"""Load only the RAM benchmark, capture one complete round and print medians."""
import argparse
import csv
import math
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "target/bench-c6-ram"
COUNTS = (1, 5, 64, 256)


def summarize(lines):
    start, *samples, done = lines
    _, mhz, stack = start.split(",")
    _, status, remaining, free, minimum = done.split(",")
    if int(status) or len(samples) != 9 * len(COUNTS):
        raise ValueError(f"incomplete benchmark or failed verification: {done}")
    rows = {n: [] for n in COUNTS}
    for line in samples:
        tag, n, build, sign, verify, size = line.split(",")
        if tag != "sample" or int(n) not in rows:
            raise ValueError(line)
        rows[int(n)].append(tuple(map(int, (build, sign, verify, size))))
    print(f"C6 {mhz} MHz, peak task stack {int(stack)-int(remaining)}/{stack} B, "
          f"free heap {free} B, minimum {minimum} B")
    print("count,build_us,sign_us,verify_us,evidence_B,sign_max_us")
    for n, group in rows.items():
        if len(group) != 9:
            raise ValueError(f"incomplete batch {n}")
        expected = {1: 3527, 5: 3527, 64: 3528, 256: 3529}
        if any(size != expected[n] or min(build, sign, verify) < 0
               for build, sign, verify, size in group):
            raise ValueError(f"invalid sample for batch {n}")
        print(n, *map(statistics.median, zip(*group)), max(row[1] for row in group), sep=",")


def energy(path):
    """Integrate one externally gated window in microjoules, without idle subtraction."""
    previous = None
    total = 0.0
    with path.open(newline="") as stream:
        samples = csv.DictReader(stream)
        for i, row in enumerate(samples, 1):
            t, v, ma = (float(row[key]) for key in ("time_us", "voltage_v", "current_ma"))
            if not all(map(math.isfinite, (t, v, ma))) or v < 0 or ma < 0:
                raise ValueError(f"invalid power sample {i}")
            if previous is not None:
                last, power = previous
                if t <= last:
                    raise ValueError("timestamps must strictly increase")
                total += (power + v * ma) * (t - last) / 2000
            previous = t, v * ma
        if previous is None or i < 2:
            raise ValueError("need at least two power samples")
    print(f"Window energy {total:.3f} uJ")


def capture(port):
    import serial
    image = BUILD / "vertices_bench.bin"
    if not image.exists() or "CONFIG_APP_BUILD_TYPE_PURE_RAM_APP=y" not in (BUILD / "sdkconfig").read_text().splitlines():
        raise SystemExit("Build the RAM image with just bench-c6 first")
    subprocess.run([sys.executable, "-m", "esptool", "--chip", "esp32c6",
                    "--port", port, "--no-stub", "load-ram", image], check=True)
    lines = []
    end = time.monotonic() + 180
    with serial.Serial(port=None, baudrate=115200, timeout=1) as uart:
        uart.dtr = uart.rts = False
        uart.port = port
        uart.open()
        while time.monotonic() < end:
            line = uart.readline().decode("ascii", "replace").strip()
            if line.startswith("start,"):
                lines = [line]
            elif lines and line.startswith(("sample,", "done,")):
                lines.append(line)
                if line.startswith("done,"):
                    (BUILD / "capture.csv").write_text("\n".join(lines) + "\n")
                    return lines
    raise SystemExit("No complete benchmark received within 180 seconds")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--port", help="ESP32-C6 USB serial port. Resets the running application.")
    source.add_argument("--file", type=Path, help="Summarize a saved capture without opening a device")
    source.add_argument("--energy", type=Path, help="Integrate one gated time_us,voltage_v,current_ma CSV")
    args = parser.parse_args()
    if args.energy:
        energy(args.energy)
    else:
        summarize(args.file.read_text().splitlines() if args.file else capture(args.port))
