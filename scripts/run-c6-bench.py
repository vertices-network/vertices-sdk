#!/usr/bin/env python3
"""Load only the RAM benchmark, capture one complete round and print medians."""
import argparse
import csv
import math
import statistics
from contextlib import redirect_stdout
from threading import Event, Thread
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "target/bench-c6-ram"
COMPARE_BUILD = ROOT / "target/bench-c6-compare"
MODES = ("reduced", "full")
SIZES = {1: 3527, 5: 3527, 64: 3528, 256: 3529}
COUNTS = (1, 5, 64, 256)
TOTAL = 9 * len(COUNTS)
TIMEOUT = 180


def summarize_pairs(samples, stack, remaining):
    groups = {mode: [] for mode in MODES}
    for i, line in enumerate(samples):
        tag, mode, trial, n, build, sign, verify, size, unused = line.split(",")
        index = i % TOTAL
        if (tag != "sample" or mode != MODES[i // TOTAL] or int(trial) != index
                or int(n) != COUNTS[index // 9] or int(size) != SIZES[int(n)]
                or min(int(build), int(sign), int(verify)) <= 0
                or not 0 < remaining <= int(unused) <= stack):
            raise ValueError(f"invalid paired sample {i}: {line}")
        groups[mode].append((int(sign), int(verify), stack - int(unused)))

    print("mode,sign_median_us,sign_max_us,verify_median_us,cumulative_stack_B")
    for mode, group in groups.items():
        signs, verifies, peaks = zip(*group)
        print(mode, statistics.median(signs), max(signs), statistics.median(verifies),
              max(peaks), sep=",")
    for field, name in enumerate(("sign", "verify")):
        ratios = [a[field] / b[field] for a, b in zip(groups["reduced"], groups["full"])]
        print(f"Median paired {name} speedup {statistics.median(ratios):.3f}x ({TOTAL} pairs)")


def summarize(lines):
    start, *samples, done = lines
    tag, mhz, stack, *suffix = start.split(",")
    if tag != "start" or suffix not in ([], ["compare"]):
        raise ValueError(start)
    total = TOTAL * (2 if suffix else 1)
    tag, status, remaining, free, minimum = done.split(",")
    if tag != "done" or int(status) or len(samples) != total:
        raise ValueError(f"incomplete benchmark or failed verification: {done}")
    print(f"C6 {mhz} MHz, peak task stack {int(stack)-int(remaining)}/{stack} B, "
          f"free heap {free} B, minimum {minimum} B")
    if suffix:
        return summarize_pairs(samples, int(stack), int(remaining))
    rows = {n: [] for n in COUNTS}
    for line in samples:
        tag, n, build, sign, verify, size = line.split(",")
        if tag != "sample" or int(n) not in rows:
            raise ValueError(line)
        rows[int(n)].append(tuple(map(int, (build, sign, verify, size))))
    print("count,build_us,sign_us,verify_us,evidence_B,sign_max_us")
    for n, group in rows.items():
        if len(group) != 9:
            raise ValueError(f"incomplete batch {n}")
        if any(size != SIZES[n] or min(build, sign, verify) < 0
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


def upload(uart, build):
    from esptool import FatalError, load_ram
    from esptool.targets import ESP32C6ROM

    image = build / "vertices_bench.bin"
    if not image.exists() or "CONFIG_APP_BUILD_TYPE_PURE_RAM_APP=y" not in (build / "sdkconfig").read_text().splitlines():
        recipe = "bench-c6-compare" if build == COMPARE_BUILD else "bench-c6"
        raise SystemExit(f"Build the RAM image with just {recipe} first")
    progress(f"Loading RAM benchmark on {uart.port}…")
    start = time.monotonic()
    finished = Event()

    def heartbeat():
        while not finished.wait(5):
            progress(f"[{time.monotonic() - start:5.1f}s] Waiting for esptool to finish the RAM upload…")

    worker = Thread(target=heartbeat, daemon=True)
    worker.start()
    try:
        # Keep the same serial handle through MEM_END and the first console
        # bytes. Reopening the USB port can change DTR/RTS or lose boot logs.
        with redirect_stdout(sys.stderr):
            rom = ESP32C6ROM(uart)
            rom.connect()
            load_ram(rom, str(image))
    except FatalError as error:
        raise SystemExit(f"RAM upload failed: {error}") from error
    finally:
        finished.set()
        worker.join()


def read_round(uart, clock=time.monotonic, *, compare=False):
    total = TOTAL * (2 if compare else 1)
    lines = []
    start = clock()
    last_update = start
    joined_midway = False
    last_watchdog = None
    progress(f"Listening on {uart.port} for a full round ({total} samples, {TIMEOUT}s timeout)…")
    while clock() - start < TIMEOUT:
        line = uart.readline().decode("ascii", "replace").strip()
        now = clock()
        elapsed = now - start
        prefix = f"[{elapsed:5.1f}s]"
        if not line:
            if now - last_update >= 5:
                state = f"{len(lines)-1}/{total} samples" if lines else "waiting for a start marker"
                progress(f"{prefix} No new serial output, {state} ({max(0, TIMEOUT-elapsed):.0f}s left).")
                last_update = now
            continue

        if line.startswith("rst:") and "SPI_FAST_FLASH_BOOT" in line:
            last_update = now
            lines = []
            joined_midway = False
            progress(f"{prefix} Device: {line!r}")
            if "TG0_WDT_HPSYS" in line:
                if last_watchdog is not None and now - last_watchdog < 5:
                    raise SystemExit(
                        "Repeated TG0 watchdog resets during SPI flash boot. "
                        "Disconnect power, reconnect with BOOT released, then retry --port."
                    )
                last_watchdog = now
            continue

        tag, *fields = line.split(",")
        if tag in ("sample", "done") and not lines:
            if not joined_midway or now - last_update >= 5:
                progress(f"{prefix} Receiving a partial round. Waiting for the next start marker…")
                joined_midway = True
                last_update = now
            continue
        last_update = now
        if tag == "start" and len(fields) >= 2 and all(v.isdecimal() for v in fields[:2]):
            if fields[2:] != (["compare"] if compare else []):
                raise SystemExit("Unexpected benchmark mode. Check --compare and the loaded RAM image.")
            if lines:
                progress(f"{prefix} Discarding incomplete round ({len(lines)-1}/{total}).")
            lines = [line]
            last_watchdog = None
            mhz, stack = fields[:2]
            progress(f"{prefix} Round started at {mhz} MHz with {stack} B of task stack.")
        elif tag == "sample":
            label = ""
            if compare and len(fields) == 8 and fields[0] in MODES:
                label = f"{fields[0]:7}  "
                fields = fields[2:-1]
            if len(fields) != 5 or not all(v.isdecimal() for v in fields):
                progress(f"{prefix} Malformed sample: {line!r}")
                continue
            count, build, sign, verify, size = fields
            lines.append(line)
            progress(f"{prefix} {len(lines)-1:2d}/{total}  {label}n={count:>3}  "
                     f"build {build} µs  sign {sign} µs  verify {verify} µs  {size} B")
        elif tag == "done" and len(fields) == 4:
            if fields[0] != "0":
                raise SystemExit(f"{prefix} Device reported benchmark failure: {line!r}")
            if len(lines) - 1 == total:
                progress(f"{prefix} Round complete.")
                return [*lines, line]
            progress(f"{prefix} Incomplete round ({len(lines)-1}/{total}). Waiting for a retry…")
            lines = []
            joined_midway = False
        else:
            progress(f"{prefix} Device: {line!r}")
    state = f"{len(lines)-1}/{total} samples" if lines else "no start marker"
    raise SystemExit(f"Capture timed out after {TIMEOUT}s ({state}).")


def capture(port, *, load, compare=False):
    import serial
    build = COMPARE_BUILD if compare else BUILD
    with serial.Serial(port=None, baudrate=115200, timeout=1) as uart:
        uart.dtr = uart.rts = False
        uart.port = port
        uart.open()
        if load:
            upload(uart, build)
        lines = read_round(uart, compare=compare)
    summarize(lines)
    build.mkdir(parents=True, exist_ok=True)
    path = build / "capture.csv"
    path.write_text("\n".join(lines) + "\n")
    progress(f"Saved {path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--port", help="ESP32-C6 USB serial port. Resets the running application.")
    source.add_argument("--listen", metavar="PORT", help="Listen to a running benchmark without reloading RAM")
    source.add_argument("--file", type=Path, help="Summarize a saved capture without opening a device")
    source.add_argument("--energy", type=Path, help="Integrate one gated time_us,voltage_v,current_ma CSV")
    parser.add_argument("--compare", action="store_true", help="Use the paired reduced/full RAM image")
    args = parser.parse_args()
    if args.compare and not (args.port or args.listen):
        parser.error("--compare requires --port or --listen. Saved captures are detected automatically.")
    if args.energy:
        energy(args.energy)
    elif args.file:
        summarize(args.file.read_text().splitlines())
    else:
        try:
            capture(args.port or args.listen, load=bool(args.port), compare=args.compare)
        except KeyboardInterrupt:
            raise SystemExit("Benchmark interrupted.") from None
