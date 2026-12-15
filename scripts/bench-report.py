#!/usr/bin/env python3
"""Validate one benchmark round from a file, stdin or serial console and print medians."""
import argparse
import csv
import math
import statistics
import sys
import time
from pathlib import Path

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
                or int(build) < 0 or min(int(sign), int(verify)) <= 0
                or (stack is None and unused != "-")
                or (stack is not None and not 0 < remaining <= int(unused) <= stack)):
            raise ValueError(f"invalid paired sample {i}: {line}")
        groups[mode].append((int(sign), int(verify), stack - int(unused) if stack is not None else "-"))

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
    tag, platform, stack, *suffix = start.split(",")
    if tag != "start" or not platform or suffix not in ([], ["compare"]):
        raise ValueError(start)
    total = TOTAL * (2 if suffix else 1)
    tag, status, remaining, free, minimum = done.split(",")
    if tag != "done" or int(status) or len(samples) != total:
        raise ValueError(f"incomplete benchmark or failed verification: {done}")
    if platform.isdecimal():
        platform += " MHz"
    if stack == remaining == "-":
        stack = remaining = None
        print(platform)
    else:
        stack, remaining = int(stack), int(remaining)
        if not 0 < remaining <= stack:
            raise ValueError(f"invalid stack measurement: {done}")
        print(f"{platform}, peak task stack {stack-remaining}/{stack} B")
    if (free, minimum) != ("-", "-"):
        if not 0 <= int(minimum) <= int(free):
            raise ValueError(f"invalid heap measurement: {done}")
        print(f"free heap {free} B, minimum {minimum} B")
    if suffix:
        return summarize_pairs(samples, stack, remaining)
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


def read_round(uart, clock=time.monotonic, *, compare=False):
    total = TOTAL * (2 if compare else 1)
    lines = []
    start = clock()
    last_update = start
    joined_midway = False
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

        tag, *fields = line.split(",")
        if tag in ("sample", "done") and not lines:
            if not joined_midway or now - last_update >= 5:
                progress(f"{prefix} Receiving a partial round. Waiting for the next start marker…")
                joined_midway = True
                last_update = now
            continue
        last_update = now
        if tag == "start" and len(fields) >= 2 and fields[0] and (fields[1].isdecimal() or fields[1] == "-"):
            if fields[2:] != (["compare"] if compare else []):
                raise SystemExit("Unexpected benchmark mode. Check --compare and the running benchmark.")
            if lines:
                progress(f"{prefix} Discarding incomplete round ({len(lines)-1}/{total}).")
            lines = [line]
            progress(f"{prefix} Round started on {fields[0]}.")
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--listen", metavar="PORT", help="Read a running serial console at 115200 baud")
    source.add_argument("--file", help="CSV capture or - for stdin")
    source.add_argument("--energy", type=Path, help="Integrate one gated time_us,voltage_v,current_ma CSV")
    parser.add_argument("--compare", action="store_true", help="Expect a paired serial run")
    parser.add_argument("--out", type=Path, help="Save validated CSV")
    args = parser.parse_args()
    if args.compare and not args.listen:
        parser.error("--compare requires --listen. Saved captures are detected automatically.")
    if args.energy:
        return energy(args.energy)
    if args.file:
        lines = []
        stream = sys.stdin if args.file == "-" else Path(args.file).read_text().splitlines()
        for raw in stream:
            line = raw.strip()
            if not lines and not line.startswith("start,"):
                continue  # Ignore console boot logs.
            if line:
                if stream is sys.stdin and line.startswith("sample,") and len(lines) % 9 == 0:
                    progress(f"{lines[0].split(',')[1]}: {len(lines)} trials completed")
                lines.append(line)
    else:
        import serial
        with serial.Serial(port=None, baudrate=115200, timeout=1) as uart:
            uart.dtr = uart.rts = False
            uart.port = args.listen
            uart.open()
            lines = read_round(uart, compare=args.compare)
    summarize(lines)
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text("\n".join(lines) + "\n")
        progress(f"Saved {args.out}")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as exc:
        sys.exit(f"Invalid benchmark capture: {exc}")
    except KeyboardInterrupt:
        sys.exit("Benchmark interrupted.")
