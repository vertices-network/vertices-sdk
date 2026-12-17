"""Loopback dashboard with a POSIX simulator or direct Zenoh subscriber."""
import argparse
from collections import deque
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent
ASSETS = HERE.parents[1] / "docs" / "site" / "assets"
FILES = {
    "/": (HERE / "index.html", "text/html"),
    "/live.js": (HERE / "live.js", "text/javascript"),
    "/live.css": (HERE / "live.css", "text/css"),
    "/brand.css": (ASSETS / "brand.css", "text/css"),
    "/logo.png": (ASSETS / "vertices-network.png", "image/png"),
    "/favicon.ico": (ASSETS / "favicon.ico", "image/x-icon"),
}


class Receiver:
    """Pipe adapter to a separately restartable Rust receiver with its own archive."""

    def __init__(self, binary, folder, init):
        args = [str(Path(binary).resolve()), "--receive"] + (["--init"] if init else [])
        self.process = subprocess.Popen(args, cwd=folder, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, text=True, bufsize=1)
        try:
            ready = json.loads(self.process.stdout.readline())
            if ready["event"] != "ready":
                raise ValueError("Receiver did not open its archive")
            self.next = ready["next"]
        except Exception:
            self.stop()
            raise

    def send(self, upload):
        self.process.stdin.write(json.dumps(upload) + "\n")
        self.process.stdin.flush()
        return json.loads(self.process.stdout.readline())

    def stop(self):
        self.process.kill()
        self.process.wait()
        self.process.stdin.close()
        self.process.stdout.close()


class Monitor:
    def __init__(self, binary, folder, zenoh=None):
        self.zenoh = zenoh
        self.link_up = not zenoh
        self.fixture = not zenoh
        self.cursor = 0
        self.revision = 0
        self.binary = str(Path(binary).resolve())
        self.folder = folder
        self.lock = threading.Lock()
        self.node = None
        self.heartbeat = None
        self.drop = False
        self.device = ""
        self.width = self.uptime = self.retries = self.gaps = self.boots = 0
        self.accepted = 0
        self.receiver = None
        self.recent = deque(maxlen=10)
        self.pending = []
        self.message = "Starting node"
        self.start(init=True)

    def start(self, init=False):
        with self.lock:
            if self.node:
                return
            args = [self.binary] + (self.zenoh or (["--init"] if init else []))
            if not self.zenoh:
                self.receiver = Receiver(self.binary, self.folder, init)
                self.accepted = self.receiver.next - 1
            self.node = subprocess.Popen(args, cwd=self.folder, stdin=subprocess.PIPE,
                                         stdout=subprocess.PIPE, text=True, bufsize=1)
            self.heartbeat = None
            self.uptime = 0
            threading.Thread(target=self.consume, args=(self.node,), daemon=True).start()

    def stop(self):
        with self.lock:
            self._cut("Power cut · restore to replay the journal")

    def _cut(self, message):
        if self.node:
            self.node.kill()
            self.node.wait()
            self.node = None
        if self.receiver:
            self.receiver.stop()
            self.receiver = None
        self.message = message
        self.drop = False

    def consume(self, node):
        try:
            for raw in node.stdout:
                event = json.loads(raw)
                with self.lock:
                    if self.node is not node:
                        return
                    self.revision += 1
                    if self.zenoh:
                        self.telemetry(event)
                    elif event["event"] == "boot":
                        self.boots += 1
                        self.device, self.width = event["device"], event["width"]
                        self.message = "Replaying committed readings" if event["count"] else "Collecting readings"
                    elif event["event"] == "reading":
                        self.heartbeat = time.monotonic()
                        self.uptime = event["uptime"]
                        self.pending.append(event["row"])
                    elif event["event"] == "upload":
                        result = self.receiver.send(event)
                        if result["event"] == "gap":
                            self.gaps += 1
                            self._cut(f"Expected {result['expected']}, received {result['received']}")
                            return
                        if result["event"] != "sealed":
                            self._cut("Receiver rejected this batch · delivery stopped")
                            return
                        ack = result.pop("ack")
                        self.accept(result)
                        if self.drop:
                            self._cut("ACK lost · restore to retry the same evidence")
                            return
                        node.stdin.write(ack + "\n")
                        node.stdin.flush()
        finally:
            with self.lock:
                if self.node is node:
                    self._cut("Node stopped · inspect the server log")
            node.stdout.close()
            node.stdin.close()

    def telemetry(self, event):
        # Read-only tap. Only the local Rust subscriber can emit sealed events.
        kind = event["event"]
        if kind == "source":
            self.device, self.width = event["device"], event["width"]
            self.fixture = event["fixture"]
            self.message = "Connecting to publisher"
            return
        if kind == "offline":
            self.link_up = False
            self.message = "Publisher offline · reconnecting"
            return
        if kind == "invalid":
            self.message = "Rejected invalid reading or signed batch"
            return
        if kind == "reading":
            row = event["row"]
            previous = self.pending[-1]["seq"] if self.pending else self.cursor
            if row["seq"] <= previous:
                return
            if row["seq"] != previous + 1 or len(self.pending) == self.width:
                self.pending.clear()
            self.pending.append(row)
            self.message = "Collecting provisional readings"
        elif kind == "sealed":
            # A late join establishes a starting sequence with the first
            # verified batch. A preview must never advance this cursor.
            if event["first"] <= self.cursor:
                if any(b["digest"] == event["digest"] for b in self.recent):
                    self.retries += 1
                    self.message = "Duplicate batch suppressed"
                else:
                    self.message = "Rejected overlapping or stale batch"
                return
            if self.cursor and event["first"] != self.cursor + 1:
                self.gaps += 1
            self.cursor = event["rows"][-1]["seq"]
            self.accepted += len(event["rows"])
            self.recent.append(event)
            self.pending.clear()
            self.message = f"Verified · readings {event['first']}–{self.cursor}"
        else:
            return
        self.link_up = True
        self.heartbeat = time.monotonic()
        self.uptime = event["uptime"]

    def accept(self, event):
        # Mirror the durable decision. The dashboard never signs an ACK.
        if event["duplicate"]:
            self.retries += 1
            self.message = "Duplicate suppressed · identical signed evidence"
        else:
            self.accepted = event["rows"][-1]["seq"]
            self.recent.append(event)
            self.message = ("Recovered" if event["recovered"] else "Verified") + (
                f" · readings {event['first']}–{self.accepted}")
        self.pending.clear()

    def snapshot(self):
        with self.lock:
            age = None if self.heartbeat is None else time.monotonic() - self.heartbeat
            return dict(device=self.device, revision=self.revision, fixture=self.fixture,
                        endpoint=self.zenoh[0] if self.zenoh else None, powered=self.node is not None, width=self.width,
                        online=self.link_up and self.node is not None and age is not None and age < 3,
                        age=age, uptime=self.uptime, boots=self.boots, drop=self.drop,
                        accepted=self.accepted, retries=self.retries, gaps=self.gaps,
                        batches=list(self.recent), pending=list(self.pending), message=self.message)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def local(self):
        host = f"127.0.0.1:{self.server.server_port}"
        return self.headers.get("Host") == host and self.headers.get("Origin", "http://" + host) == "http://" + host

    def respond(self, data, mime):
        self.send_response(200)
        self.send_header("Content-Type", mime if mime.startswith("image/") else mime + "; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Security-Policy", "default-src 'self'; frame-ancestors 'none'")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if not self.local():
            return self.send_error(403)
        if self.path == "/state":
            return self.respond(json.dumps(self.server.monitor.snapshot()).encode(), "application/json")
        if self.path not in FILES:
            return self.send_error(404)
        path, mime = FILES[self.path]
        data = path.read_bytes()
        if self.path == "/brand.css":
            # Share the docs palette without requesting remote web fonts.
            data = b"\n".join(line for line in data.splitlines() if not line.startswith(b"@import"))
        self.respond(data, mime)

    def do_POST(self):
        if not self.local() or self.headers.get("X-Vertices-Demo") != "1":
            return self.send_error(403)
        monitor = self.server.monitor
        if monitor.zenoh:
            return self.send_error(405)
        if self.path == "/cut":
            monitor.stop()
        elif self.path == "/restore":
            monitor.start()
        elif self.path == "/drop":
            with monitor.lock:
                monitor.drop = not monitor.drop
        else:
            return self.send_error(404)
        self.respond(b"{}", "application/json")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--zenoh", nargs=2, metavar=("IP:PORT", "PIN"))
    args = parser.parse_args()
    if args.zenoh:
        args.zenoh[1] = str(Path(args.zenoh[1]).resolve(strict=True))
    with tempfile.TemporaryDirectory() as folder, ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
        server.monitor = Monitor(args.binary, folder, args.zenoh)
        print(f"Live demo at http://127.0.0.1:{server.server_port}/ · Ctrl-C to stop", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            server.monitor.stop()
