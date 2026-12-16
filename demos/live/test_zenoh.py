"""Exercise a real direct Zenoh session without a board, router or LAN."""
from http.client import HTTPConnection
from http.server import ThreadingHTTPServer
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time

from serve import Handler, Monitor

target = Path(sys.argv[1]).resolve()
pin = Path("tests/fixtures/device.cbor").resolve()


def wait_for(predicate):
    deadline = time.monotonic() + 22
    while time.monotonic() < deadline:
        state = monitor.snapshot()
        if predicate(state):
            return state
        time.sleep(0.05)
    raise AssertionError(state["message"])


with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    port = str(sock.getsockname()[1])

with tempfile.TemporaryDirectory() as folder, ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
    monitor = Monitor(target / "vertices-live-zenoh", folder, ["127.0.0.1:" + port, str(pin)])
    server.monitor = monitor
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        assert not monitor.snapshot()["online"]
        for action in ("cut", "restore", "drop"):
            conn = HTTPConnection("127.0.0.1", server.server_port, timeout=3)
            conn.request("POST", "/" + action, headers={"X-Vertices-Demo": "1"})
            assert conn.getresponse().status == 405
            conn.close()
        # First connection ends before the first seal. Restarting the peer
        # must allow a complete signed frame to supersede the partial preview.
        for first in (True, False):
            with subprocess.Popen([target / "examples/publisher", port]) as publisher:
                try:
                    wait_for(lambda s: s["online"] and s["pending"])
                    if not first:
                        state = wait_for(lambda s: s["accepted"] == 8)
                        batch = state["batches"][0]
                        assert len(batch["pq"]) == 6618 and len(batch["ed"]) == 128
                        assert [row["seq"] for row in batch["rows"]] == list(range(1, 9))
                        assert all(len(row["path"]) == 3 for row in batch["rows"])
                        with monitor.lock:
                            monitor.telemetry(batch)
                        assert monitor.snapshot()["accepted"] == 8
                        assert monitor.snapshot()["retries"] == 1
                        # Stop only the subscriber. The same publisher must accept
                        # a late join and continue its existing sequence.
                        monitor.stop()
                        assert not monitor.snapshot()["powered"]
                        monitor.start()
                        state = wait_for(lambda s: s["accepted"] >= 16)
                        assert state["batches"][-1]["first"] == 9
                        assert state["online"] and state["gaps"] == 0
                finally:
                    publisher.terminate()
            wait_for(lambda s: not s["online"])
        print("Verified direct Zenoh readings, reconnect, deduplication and read-only controls")
    finally:
        monitor.stop()
        server.shutdown()
