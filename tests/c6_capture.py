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
        result = run([executable, "scripts/run-c6-bench.py", option, path],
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
trace = "time_us,voltage_v,current_ma\n0,3.3,10\n1000,3.3,30\n"
check("--energy", trace, "66.000 uJ")
check("--energy", trace.replace("1000", "0"))
check("--energy", trace.replace("1000", "nan"))

read_round = run_path("scripts/run-c6-bench.py")["read_round"]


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
