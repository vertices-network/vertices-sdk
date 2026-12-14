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


def check_upload_handoff():
    from unittest.mock import Mock, patch

    # Both the ROM loader and the reader must see one already-open handle.
    runner = run_path("scripts/run-c6-bench.py")["capture"]
    uart = FakePort(capture.splitlines())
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
        with patch.dict(runner.__globals__, BUILD=folder), patch.dict("sys.modules", {
            "serial": serial, "esptool": esptool, "esptool.targets": targets,
        }), redirect_stderr(StringIO()), redirect_stdout(StringIO()):
            runner("test", load=True)
        uart.open.assert_called_once_with()
        targets.ESP32C6ROM.assert_called_once_with(uart)
        rom.connect.assert_called_once_with()
        esptool.load_ram.assert_called_once_with(rom, str(image))
        assert (folder / "capture.csv").read_text() == capture


check_upload_handoff()
