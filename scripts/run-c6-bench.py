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
TOTAL = 9 * len(COUNTS)
TIMEOUT = 180


def summarize(lines):
    start, *samples, done = lines
    _, mhz, stack = start.split(",")
    _, status, remaining, free, minimum = done.split(",")
    if int(status) or len(samples) != TOTAL:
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


def progress(message):
    print(message, file=sys.stderr, flush=True)


def upload(port):
    image = BUILD / "vertices_bench.bin"
    if not image.exists() or "CONFIG_APP_BUILD_TYPE_PURE_RAM_APP=y" not in (BUILD / "sdkconfig").read_text().splitlines():
        raise SystemExit("Build the RAM image with just bench-c6 first")
    progress(f"Loading RAM benchmark on {port}…")
    start = time.monotonic()
    with subprocess.Popen([sys.executable, "-m", "esptool", "--chip", "esp32c6",
                           "--port", port, "--no-stub", "load-ram", image],
                          stdout=sys.stderr) as loader:
        while True:
            try:
                status = loader.wait(timeout=5)
                break
            except subprocess.TimeoutExpired:
                progress(f"[{time.monotonic() - start:5.1f}s] Waiting for esptool to finish the RAM upload…")
        if status:
            raise SystemExit(f"esptool exited with status {status}. Capture did not start.")


def read_round(uart, clock=time.monotonic):
    lines = []
    start = clock()
    last_update = start
    joined_midway = False
    progress(f"Listening on {uart.port} for a full round ({TOTAL} samples, {TIMEOUT}s timeout)…")
    while clock() - start < TIMEOUT:
        line = uart.readline().decode("ascii", "replace").strip()
        now = clock()
        elapsed = now - start
        prefix = f"[{elapsed:5.1f}s]"
        if not line:
            if now - last_update >= 5:
                state = f"{len(lines)-1}/{TOTAL} samples" if lines else "waiting for a start marker"
                progress(f"{prefix} No new serial output, {state} ({max(0, TIMEOUT-elapsed):.0f}s left).")
                last_update = now
            continue

        tag, *fields = line.split(",")
        if tag in ("sample", "done") and not lines:
            if not joined_midway or now - last_update >= 5:
                progress(f"{prefix} Receiving a partial round. Waiting for the next start marker…")
                joined_midway = True
                last_update = now
            continue
        last_update = now
        if tag == "start" and len(fields) == 2 and all(v.isdecimal() for v in fields):
            if lines:
                progress(f"{prefix} Discarding incomplete round ({len(lines)-1}/{TOTAL}).")
            lines = [line]
            mhz, stack = fields
            progress(f"{prefix} Round started at {mhz} MHz with {stack} B of task stack.")
        elif tag == "sample" and len(fields) == 5 and all(v.isdecimal() for v in fields):
            count, build, sign, verify, size = fields
            lines.append(line)
            progress(f"{prefix} {len(lines)-1:2d}/{TOTAL}  n={count:>3}  "
                     f"build {build} µs  sign {sign} µs  verify {verify} µs  {size} B")
        elif tag == "done" and len(fields) == 4:
            if fields[0] != "0":
                raise SystemExit(f"{prefix} Device reported benchmark failure: {line!r}")
            if len(lines) - 1 == TOTAL:
                progress(f"{prefix} Round complete.")
                return [*lines, line]
            progress(f"{prefix} Incomplete round ({len(lines)-1}/{TOTAL}). Waiting for a retry…")
            lines = []
            joined_midway = False
        else:
            progress(f"{prefix} Device: {line!r}")
    state = f"{len(lines)-1}/{TOTAL} samples" if lines else "no start marker"
    raise SystemExit(f"Capture timed out after {TIMEOUT}s ({state}).")


def capture(port, *, load):
    import serial
    if load:
        upload(port)
    with serial.Serial(port=None, baudrate=115200, timeout=1) as uart:
        uart.dtr = uart.rts = False
        uart.port = port
        uart.open()
        lines = read_round(uart)
    summarize(lines)
    BUILD.mkdir(parents=True, exist_ok=True)
    path = BUILD / "capture.csv"
    path.write_text("\n".join(lines) + "\n")
    progress(f"Saved {path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--port", help="ESP32-C6 USB serial port. Resets the running application.")
    source.add_argument("--listen", metavar="PORT", help="Listen to a running benchmark without reloading RAM")
    source.add_argument("--file", type=Path, help="Summarize a saved capture without opening a device")
    source.add_argument("--energy", type=Path, help="Integrate one gated time_us,voltage_v,current_ma CSV")
    args = parser.parse_args()
    if args.energy:
        energy(args.energy)
    elif args.file:
        summarize(args.file.read_text().splitlines())
    else:
        try:
            capture(args.port or args.listen, load=bool(args.port))
        except KeyboardInterrupt:
            raise SystemExit("Benchmark interrupted.") from None
