"""Exercise LAN discovery, the passive console and direct flashing without hardware."""
from contextlib import redirect_stdout
import io
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch

import c6
import c6_delivery
import c6_wifi


class C6Test(unittest.TestCase):
    def test_power_cycle_requires_departure_and_same_usb_identity(self):
        board = SimpleNamespace(vid=0x303A, pid=0x1001, device="old", serial_number="A")
        other = SimpleNamespace(vid=0x303A, pid=0x1001, device="old", serial_number="B")
        returned = SimpleNamespace(vid=0x303A, pid=0x1001, device="new", serial_number="A")
        with patch("c6_delivery.list_ports.comports",
                   side_effect=[[board], [board], [], [other], [other, returned]]), \
                patch("c6_delivery.time.sleep"), redirect_stdout(io.StringIO()):
            serial = c6_delivery.usb_identity("old")
            self.assertEqual(c6_delivery.power_cycle(serial), "new")

    def test_nor_does_not_service_host_storage_requests(self):
        args = SimpleNamespace(nor="reset", binary="receiver", native=None)
        with tempfile.TemporaryDirectory() as folder, patch("c6_delivery.Receiver") as receiver, \
                patch("c6_delivery.connection") as connection, patch("c6_delivery.ready"), \
                patch("c6_delivery.frame", return_value=(b"w", 0, bytes(256))):
            connection.return_value.__enter__.return_value = (None, io.BytesIO())
            receiver.return_value.next = 1
            with self.assertRaisesRegex(ValueError, "Unexpected operation in NOR mode"):
                c6_delivery.run(args, Path(folder))
            self.assertFalse((Path(folder) / "device").exists())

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

    def test_discovery_uses_matching_nonce_and_source(self):
        with patch("c6.socket.socket") as sock, patch("c6.os.urandom", return_value=b"abcdefgh"):
            udp = sock.return_value.__enter__.return_value
            peer = ("192.0.2.3", 7448)
            udp.recvfrom.side_effect = [
                (b"VTX-C6/1+abcdefgh", ("192.0.2.9", 123)),
                (b"VTX-C6/1+oldnonce", ("192.0.2.9", 7448)),
                (b"VTX-C6/1~abcdefgh", peer), TimeoutError(),
                (b"VTX-C6/1+abcdefgh", peer),
            ]
            with redirect_stdout(io.StringIO()) as log:
                self.assertEqual(c6.discover(), "192.0.2.3:7447")
            self.assertIn("waiting for SNTP", log.getvalue())
            self.assertEqual(udp.sendto.call_count, 2)
            udp.sendto.assert_called_with(b"VTX-C6/1?abcdefgh", ("255.255.255.255", 7448))

    def test_sntp_timeout_is_distinct_from_discovery_timeout(self):
        for pending, message in [(True, "no time sync"), (False, "No Pico")]:
            with patch("c6.socket.socket") as sock, patch("c6.os.urandom", return_value=b"abcdefgh"), \
                    patch("c6.time.monotonic", side_effect=[0, 0, 0, 3, 3, 3]), redirect_stdout(io.StringIO()):
                udp = sock.return_value.__enter__.return_value
                udp.recvfrom.side_effect = [(b"VTX-C6/1~abcdefgh", ("192.0.2.1", 7448))] if pending else [TimeoutError()]
                with self.assertRaisesRegex(ValueError, message):
                    c6.discover(timeout=2)

    def test_manual_address(self):
        for bad in ["127.0.0.1", "0.0.0.0", "224.1.1.1", "255.255.255.255", "/dev/cu.usbmodem"]:
            with self.assertRaises(ValueError):
                c6.endpoint(bad)
        with patch("c6.SUBSCRIBER", Path(__file__)), patch("c6.discover") as discover, \
                patch("c6.sys.argv", ["c6.py", "--address", "192.0.2.8"]), patch("c6.os.execv") as launch:
            c6.main()
            discover.assert_not_called()
            self.assertEqual(launch.call_args.args[1][-2], "192.0.2.8:7447")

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

    def test_log_view_is_passive(self):
        with patch("c6.open_port") as port, patch("c6.sys.argv", ["c6.py", "--port", "mock", "--logs"]), \
                redirect_stdout(io.StringIO()) as log:
            link = port.return_value.__enter__.return_value
            link.read_until.side_effect = [b"VERTICES-C6 SNTP\r\n", b"test\x1b[2J\n", KeyboardInterrupt]
            c6.main()
            link.write.assert_not_called()
            self.assertIn("VERTICES-C6 SNTP\ntest\\x1b[2J\n", log.getvalue())

    def test_attach_hands_dhcp_address_to_dashboard(self):
        with patch("c6.SUBSCRIBER", Path(__file__)), \
                patch("c6.open_port") as link, patch("c6.discover", return_value="192.0.2.3:7447"), patch("c6.flash") as flash, \
                patch("c6.sys.argv", ["c6.py"]), patch("c6.os.execv") as launch:
            c6.main()
            flash.assert_not_called()
            link.assert_not_called()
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
