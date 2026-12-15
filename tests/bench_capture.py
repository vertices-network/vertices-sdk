"""Offline checks for the serial and power trace readers. No device I/O."""
from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
from runpy import run_path
from subprocess import run
from sys import executable
from tempfile import TemporaryDirectory


def check(option, text, expected=None):
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "fixture.csv"
        path.write_text(text)
        result = run([executable, "scripts/bench-report.py", option, path],
                     text=True, capture_output=True)
        if expected is None:
            assert result.returncode != 0
        else:
            assert result.returncode == 0 and expected in result.stdout, result


rows = [f"sample,{n},1,{i},2,{size}\n" for n, size in
        [(1, 3527), (5, 3527), (64, 3528), (256, 3529)] for i in range(1, 10)]
capture = "start,160,65536\n" + "".join(rows) + "done,0,1234,10000,9000\n"
check("--file", capture, "256,1,5,2,3529,9")
check("--file", capture.replace("done,0", "done,-1"))
check("--file", capture.replace(rows[0], ""))
check("--file", capture.replace("3527", "99"))
# Uneven signing times distinguish the median of paired ratios from
# the ratio of medians. Keep trial IDs and batch boundaries in wire order.
paired_rows = []
for mode in ("reduced", "full"):
    for trial in range(36):
        n, size = [(1, 3527), (5, 3527), (64, 3528), (256, 3529)][trial // 9]
        sign = ([2, 30, 200] if mode == "reduced" else [1, 100, 10])[trial % 3]
        unused = 90000 if mode == "reduced" else 40000
        paired_rows.append(f"sample,{mode},{trial},{n},1,{sign},2,{size},{unused}\n")
paired = "start,160,131072,compare\n" + "".join(paired_rows) + "done,0,40000,120000,120000\n"
check("--file", paired, "Median paired sign speedup 2.000x (36 pairs)")
check("--file", paired, "full,10.0,100,2.0,91072")
check("--file", paired.replace("done,0", "done,-1"))
check("--file", paired.replace(paired_rows[0], ""))
check("--file", paired.replace(paired_rows[0], paired_rows[1]))
check("--file", paired.replace("full,0,", "reduced,0,"))
check("--file", paired.replace("full,9,5,", "full,9,1,"))
check("--file", paired.replace(",3528,", ",3527,"))
check("--file", paired.replace(",1,100,2,", ",1,0,2,"))
check("--file", paired.replace(",90000", ",39999"))
trace = "time_us,voltage_v,current_ma\n0,3.3,10\n1000,3.3,30\n"
check("--energy", trace, "66.000 uJ")
check("--energy", trace.replace("1000", "0"))
check("--energy", trace.replace("1000", "nan"))

read_round = run_path("scripts/bench-report.py")["read_round"]


class FakePort:
    port = "test"

    def __init__(self, stream):
        self.lines = iter(stream)
        self.now = 0

    def readline(self):
        self.now += 1
        return next(self.lines, "").encode("ascii")


def listen(stream, expected_error=None):
    uart = FakePort(stream)
    log = StringIO()
    with redirect_stderr(log):
        try:
            result = read_round(uart, lambda: uart.now)
        except SystemExit as error:
            assert expected_error and expected_error in str(error), error
        else:
            assert expected_error is None and result == capture.splitlines()
    return log.getvalue()


start, *samples, done = capture.splitlines()
log = listen([""] * 5 + ["booting", samples[-1], done, start, samples[0], done,
                          start, *samples, done])
assert "175s left" in log and "booting" in log and "partial round" in log
assert "Incomplete round (1/36)" in log and "36/36" in log and "sign 9 µs" in log
assert "Round complete" in log
assert "1/36 samples" in listen([start, samples[0]], "timed out")
listen([start, done.replace("done,0", "done,-1")], "benchmark failure")

listen(paired.splitlines(), "Unexpected benchmark mode")

for platform in ("posix", "embassy"):
    native = (paired.replace("160,131072", f"{platform},-")
              .replace(",90000", ",-").replace(",40000", ",-")
              .replace(",120000,120000", ",-,-"))
    check("--file", native, "Median paired sign speedup 2.000x (36 pairs)")
    check("--file", native.replace(",3527,-", ",3527,1"))
    check("--file", native.replace("done,0", "done,1"))

zephyr = "boot log\n" + paired.replace("160,", "zephyr,").replace(",120000,120000", ",-,-")
check("--file", zephyr, "zephyr, peak task stack 91072/131072 B")
check("--file", zephyr.replace("done,0,40000", "done,0,0"))
check("--file", zephyr + zephyr)
