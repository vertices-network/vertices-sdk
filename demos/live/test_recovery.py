"""Exercise real process loss, replay, hybrid proof verification and lost ACK."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from serve import Monitor, Receiver


def wait_for(predicate):
    timeout = time.monotonic() + 16
    while time.monotonic() < timeout:
        state = monitor.snapshot()
        if predicate(state):
            return state
        time.sleep(0.03)
    raise AssertionError(state["message"])


with tempfile.TemporaryDirectory() as folder:
    monitor = Monitor(sys.argv[1], folder)
    try:
        initial = wait_for(lambda s: len(s["pending"]) >= 2)
        monitor.stop()
        assert not monitor.snapshot()["online"]
        monitor.start()
        replay = wait_for(lambda s: s["accepted"] >= 2 and s["pending"])
        batch = replay["batches"][0]
        assert batch["recovered"] and len(batch["pq"]) == 6618 and len(batch["ed"]) == 128
        assert [r["leaf"] for r in initial["pending"]] == [r["leaf"] for r in batch["rows"][:2]]
        with monitor.lock:
            monitor.drop = True
        lost = wait_for(lambda s: not s["powered"])
        assert "ACK lost" in lost["message"]
        monitor.start()
        retry = wait_for(lambda s: s["retries"] == 1 and s["online"])
        assert retry["accepted"] == lost["accepted"]
        assert retry["pending"][0]["seq"] == lost["accepted"] + 1
        assert not retry["gaps"]
        print("Recovered signed readings and suppressed byte-identical retry after lost ACK")
    finally:
        monitor.stop()

# Lose the very first receipt and discard all three processes' in-memory state.
with tempfile.TemporaryDirectory() as folder:
    monitor = Monitor(sys.argv[1], folder)
    try:
        with monitor.lock:
            monitor.drop = True
        lost = wait_for(lambda s: not s["powered"])
        assert "ACK lost" in lost["message"] and lost["accepted"] == 8
    finally:
        monitor.stop()
    archive = Path(folder, "archive")
    [first] = archive.glob("*.batch")
    original = first.read_bytes()
    receiver = Receiver(sys.argv[1], folder, False)
    assert receiver.next == 9
    try:
        node = subprocess.Popen([Path(sys.argv[1]).resolve()], cwd=folder, text=True,
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        try:
            assert json.loads(node.stdout.readline())["count"] == 8
            upload = json.loads(node.stdout.readline())
            retry = receiver.send(upload)
            assert retry["duplicate"] and retry["digest"] == lost["batches"][0]["digest"]
            for forged in (retry["digest"], "00" * 64):
                node.stdin.write(forged + "\n")
                node.stdin.flush()
                assert json.loads(node.stdout.readline()) == upload
            node.stdin.write(retry["ack"] + "\n")
            node.stdin.flush()
            assert json.loads(node.stdout.readline())["row"]["seq"] == 9
            assert list(archive.glob("*.batch")) == [first] and first.read_bytes() == original
        finally:
            node.kill()
            node.wait()
            node.stdout.close()
            node.stdin.close()
    finally:
        receiver.stop()
    print("Both processes restarted. One durable batch for 1–8, invalid ACKs rejected, resumed at 9.")
