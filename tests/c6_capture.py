"""Offline checks for the serial and power trace readers. No device I/O."""
from contextlib import redirect_stderr, redirect_stdout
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

# A flash boot invalidates any partially collected RAM round. Repeated
# watchdog resets should terminate promptly while preserving the first PC.
reset = "rst:0x7 (TG0_WDT_HPSYS),boot:0xc (SPI_FAST_FLASH_BOOT)"
rom = "ESP-ROM:esp32c6-20220919"
log = listen([rom, reset, "Saved PC:0x40024a16", rom, reset], "Repeated TG0 watchdog")
assert "Saved PC:0x40024a16" in log
listen([start, samples[0], reset, *samples[1:], done, start, *samples, done])
listen(paired.splitlines(), "Unexpected benchmark mode")


def check_upload_handoff(compare=False):
    from unittest.mock import Mock, patch

    # Both the ROM loader and the reader must see one already-open handle.
    runner = run_path("scripts/run-c6-bench.py")["capture"]
    data = paired if compare else capture
    uart = FakePort(data.splitlines())
    uart.open = Mock()
    serial = Mock()
    serial.Serial.return_value.__enter__ = Mock(return_value=uart)
    serial.Serial.return_value.__exit__ = Mock(return_value=False)
    rom = Mock()
    esptool = Mock()
    targets = Mock(ESP32C6ROM=Mock(return_value=rom))
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        image = folder / "vertices_bench.bin"
        image.touch()
        (folder / "sdkconfig").write_text("CONFIG_APP_BUILD_TYPE_PURE_RAM_APP=y\n")
        key = "COMPARE_BUILD" if compare else "BUILD"
        log = StringIO()
        with patch.dict(runner.__globals__, {key: folder}), patch.dict("sys.modules", {
            "serial": serial, "esptool": esptool, "esptool.targets": targets,
        }), redirect_stderr(log), redirect_stdout(StringIO()):
            runner("test", load=True, compare=compare)
        if compare:
            assert "72/72" in log.getvalue() and "reduced" in log.getvalue() and "full" in log.getvalue()
        uart.open.assert_called_once_with()
        targets.ESP32C6ROM.assert_called_once_with(uart)
        rom.connect.assert_called_once_with()
        esptool.load_ram.assert_called_once_with(rom, str(image))
        assert (folder / "capture.csv").read_text() == data


check_upload_handoff()
check_upload_handoff(compare=True)
