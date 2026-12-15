"""Exercise the USB setup exchange and flash safeguards without hardware."""
from contextlib import redirect_stdout
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import c6
import c6_wifi


class SerialFixture:
    def __init__(self, *lines):
        self.lines = iter(lines)
        self.writes = []

    def read_until(self, *args):
        return next(self.lines)

    def write(self, data):
        self.writes.append(data)


class C6Test(unittest.TestCase):
    def test_build_settings(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / ".envrc"
            path.write_text('use flake\nexport WIFI_SSID="A B"\nWIFI_PASSWORD=\'12345678\'\n')
            out = Path(folder)
            c6_wifi.prepare(path, out)
            self.assertEqual((out / "ssid").read_bytes(), b"A B")
            self.assertEqual((out / "password").read_bytes(), b"12345678")
            self.assertEqual((out / "password").stat().st_mode & 0o077, 0)
            path.write_text('WIFI_SSID=test\nWIFI_PASSWORD="too few"\n')
            with self.assertRaises(ValueError):
                c6_wifi.prepare(path, out)

    def test_clock_only(self):
        link = SerialFixture(b"ESP-ROM:esp32c6\n", b"VERTICES-C6 CLOCK\r\n",
                             b"VERTICES-C6 ASSOCIATED\n", b"VERTICES-C6 IP 192.0.2.3\n")
        with patch("c6.time.time", return_value=42), redirect_stdout(io.StringIO()):
            self.assertEqual(c6.sync_clock(link), "192.0.2.3:7447")
        self.assertEqual(link.writes, [b"TIME 42\n"])

    def test_associated_before_clock_and_retry(self):
        link = SerialFixture(b"VERTICES-C6 ASSOCIATED\n", b"VERTICES-C6 CLOCK\n",
                             b"VERTICES-C6 CLOCK\n", b"VERTICES-C6 CLOCK SYNCED\n",
                             b"VERTICES-C6 IP 192.0.2.4\n")
        log = io.StringIO()
        with patch("c6.time.time", side_effect=[42, 44]), redirect_stdout(log):
            self.assertEqual(c6.sync_clock(link), "192.0.2.4:7447")
        self.assertEqual(link.writes, [b"TIME 42\n", b"TIME 44\n"])
        self.assertIn("VERTICES-C6 ASSOCIATED\nVERTICES-C6 CLOCK\n", log.getvalue())

    def test_open_releases_reset_lines_before_opening(self):
        with patch("c6.serial.Serial") as serial:
            link = serial.return_value

            def check_open():
                self.assertIs(link.rts, False)
                self.assertIs(link.dtr, False)
                self.assertEqual(link.port, "mock")

            link.open.side_effect = check_open
            self.assertIs(c6.open_port("mock"), link)
            self.assertIsNone(serial.call_args.kwargs["port"])
            link.open.assert_called_once()

    def test_reset_can_reenumerate_usb_once(self):
        with patch("c6.open_port") as port, patch("c6.time.sleep"), redirect_stdout(io.StringIO()):
            link = port.return_value.__enter__.return_value
            link.read_until.side_effect = [c6.serial.SerialException("disconnect"),
                                           b"VERTICES-C6 IP 192.0.2.3\n"]
            self.assertEqual(c6.attach("mock"), "192.0.2.3:7447")
            self.assertEqual(port.call_count, 2)
            link.read_until.side_effect = c6.serial.SerialException("disconnect")
            with self.assertRaises(c6.serial.SerialException):
                c6.attach("mock")
            self.assertEqual(port.call_count, 4)

    def test_log_view_is_passive(self):
        with patch("c6.open_port") as port, patch("c6.sys.argv", ["c6.py", "--port", "mock", "--logs"]), \
                redirect_stdout(io.StringIO()) as log:
            link = port.return_value.__enter__.return_value
            link.read_until.side_effect = [b"VERTICES-C6 CLOCK\r\n", b"test\x1b[2J\n", KeyboardInterrupt]
            c6.main()
            link.write.assert_not_called()
            self.assertIn("VERTICES-C6 CLOCK\ntest\\x1b[2J\n", log.getvalue())

    def test_silence_prompts_reset_before_early_timeout(self):
        with patch("c6.time.monotonic", side_effect=[0, 0, 5, 15]), redirect_stdout(io.StringIO()) as log:
            with self.assertRaisesRegex(ValueError, "No serial data"):
                c6.sync_clock(SerialFixture(b"", b""))
            self.assertIn("Tap RESET", log.getvalue())

    def test_dhcp_timeout_after_clock_sync(self):
        link = SerialFixture(b"VERTICES-C6 ASSOCIATED\n", b"VERTICES-C6 CLOCK\n",
                             b"VERTICES-C6 CLOCK SYNCED\n", b"")
        with patch("c6.time.monotonic", side_effect=[0, 0, 1, 2, 20, 91]), redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(ValueError, "Check DHCP"):
                c6.sync_clock(link)

    def test_report_rom_failures(self):
        with redirect_stdout(io.StringIO()) as log:
            with self.assertRaisesRegex(ValueError, "download mode"):
                c6.sync_clock(SerialFixture(b"waiting for download\n"))
            with self.assertRaisesRegex(ValueError, "Repeated C6 resets"):
                c6.sync_clock(SerialFixture(*[b"rst:0x7 (TG0_WDT_HPSYS)\n"] * 3))
            self.assertIn("TG0_WDT_HPSYS", log.getvalue())

    def test_old_firmware_requires_reflash(self):
        link = SerialFixture(b"VERTICES-C6 READY 1\n")
        with self.assertRaisesRegex(ValueError, "Reflash"):
            c6.sync_clock(link)
        self.assertFalse(link.writes)

    def test_no_setup_on_an_unrecognized_or_already_running_device(self):
        link = SerialFixture(b"READY\n", b"VERTICES-C6 IP 192.0.2.1\n")
        self.assertEqual(c6.sync_clock(link), "192.0.2.1:7447")
        self.assertFalse(link.writes)
        with self.assertRaises(ValueError):
            c6.sync_clock(SerialFixture(b"VERTICES-C6 PANIC\n"))

    def test_attach_hands_dhcp_address_to_dashboard(self):
        with patch("c6.SUBSCRIBER", Path(__file__)), \
                patch("c6.attach", return_value="192.0.2.3:7447"), patch("c6.flash") as flash, \
                patch("c6.sys.argv", ["c6.py", "--port", "mock"]), patch("c6.os.execv") as launch:
            c6.main()
            flash.assert_not_called()
            self.assertEqual(launch.call_args.args[1][-5:],
                             ["--port", "8767", "--zenoh", "192.0.2.3:7447", str(c6.PIN)])

    def test_flash_writes_directly(self):
        with patch("c6.ELF", Path(__file__)), patch("c6.shutil.which", return_value="espflash"), \
                patch("c6.subprocess.run") as run:
            c6.flash("mock")
            run.assert_called_once_with(
                ["espflash", "flash", "--skip-update-check", "--non-interactive",
                 "--chip", "esp32c6", "--port", "mock", "--flash-size", "4mb", str(c6.ELF)],
                check=True,
            )


if __name__ == "__main__":
    unittest.main()
