"""Generate the test-only enrollment independently with OpenSSL 3.5+."""
import sys
from pathlib import Path
from subprocess import run

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "crates/vertices-core/tests/fixtures"))
from generate import encode


def public_key(prefix, seed, length):
    # PKCS#8 test seeds are intentionally public. Extract the raw key from SPKI.
    result = run(["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
                 input=bytes.fromhex(prefix) + bytes([seed]) * 32,
                 capture_output=True, check=True)
    return result.stdout[-length:]


def enrollment():
    ed = public_key("302e020100300506032b657004220420", 0x42, 32)
    pq = public_key("3034020100300b060960864801650304031204228020", 0x24, 1952)
    return [b"vertices.network/enrollment", 1, 1, b"vertices-device1", 1, 1,
            2**64 - 1, 0, ed, pq]


if __name__ == "__main__":
    Path(__file__).with_name("fixtures").joinpath("device.cbor").write_bytes(encode(enrollment()))
