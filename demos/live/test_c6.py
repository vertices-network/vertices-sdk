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
