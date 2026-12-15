"""Exercise the USB setup exchange and flash safeguards without hardware."""
from contextlib import redirect_stdout
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import c6


class SerialFixture:
    def __init__(self, *lines):
        self.lines = iter(lines)
        self.writes = []

    def read_until(self, *args):
        return next(self.lines)

    def write(self, data):
        self.writes.append(data)


class C6Test(unittest.TestCase):
    def test_setup(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / ".envrc"
            path.write_text('use flake\nexport WIFI_SSID="A B"\nWIFI_PASSWORD=\'12345678\'\n')
            wifi = c6.credentials(path)
        link = SerialFixture(b"ESP-ROM:esp32c6\n", b"VERTICES-C6 READY 1\r\n",
                             b"VERTICES-C6 ASSOCIATED\n", b"VERTICES-C6 IP 192.0.2.3\n")
        log = io.StringIO()
        with patch("c6.time.time", return_value=42), redirect_stdout(log):
            self.assertEqual(c6.provision(link, wifi), "192.0.2.3:7447")
        self.assertEqual(link.writes, [b"VTX1 42 412042 3132333435363738\n"])
        self.assertNotIn("12345678", log.getvalue())
        self.assertNotIn("3132333435363738", log.getvalue())

    def test_no_setup_on_an_unrecognized_or_already_running_device(self):
        link = SerialFixture(b"READY\n", b"VERTICES-C6 IP 192.0.2.1\n")
        self.assertEqual(c6.provision(link, (b"network", b"password")), "192.0.2.1:7447")
        self.assertFalse(link.writes)
        with self.assertRaises(ValueError):
            c6.provision(SerialFixture(b"VERTICES-C6 PANIC\n"), (b"", b""))

    def test_attach_hands_dhcp_address_to_dashboard(self):
        with patch("c6.SUBSCRIBER", Path(__file__)), patch("c6.credentials", return_value=(b"a", b"b")), \
                patch("c6.attach", return_value="192.0.2.3:7447"), patch("c6.flash") as flash, \
                patch("c6.sys.argv", ["c6.py", "--port", "mock"]), patch("c6.os.execv") as launch:
            c6.main()
            flash.assert_not_called()
            self.assertEqual(launch.call_args.args[1][-5:],
                             ["--port", "8767", "--zenoh", "192.0.2.3:7447", str(c6.PIN)])

    def test_no_flash_after_short_backup(self):
        with tempfile.TemporaryDirectory() as folder:
            with patch("c6.TARGET", Path(folder)), patch("c6.ELF", Path(__file__)), \
                    patch("c6.shutil.which", return_value="espflash"), \
                    patch("c6.subprocess.run") as run:
                run.side_effect = lambda cmd, check: Path(cmd[-1]).touch()
                with self.assertRaisesRegex(ValueError, "Incomplete backup"):
                    c6.flash("mock")
                self.assertEqual(run.call_count, 1)
                self.assertEqual(run.call_args.args[0][1], "read-flash")


if __name__ == "__main__":
    unittest.main()
