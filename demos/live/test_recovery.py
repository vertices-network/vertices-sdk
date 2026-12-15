"""Exercise real process loss, replay, hybrid proof verification and lost ACK."""
import sys
import tempfile
import time
from serve import Monitor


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
