"""Offline checks for the serial and power trace readers. No device I/O."""
from pathlib import Path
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
