"""Black-box CLI checks. Run from the repository root with just test batch."""
import sys
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory

from demo_pin import enrollment
from generate import digest, encode, root

SIM = Path(sys.argv[1]) / "vertices-sim"
VERIFY = SIM.with_name("vertices-verify")
PIN = Path("tests/fixtures/device.cbor")


def call(*args, reject=None):
    result = run(list(map(str, args)), text=True, capture_output=True, timeout=30)
    expected = 0 if reject is None else 1
    if result.returncode != expected or (reject and reject not in result.stderr):
        raise AssertionError((args, result.returncode, result.stdout, result.stderr))
    return result.stdout


def simulate(out, count, *indices, first=1, export=False, reject=None):
    flags = [arg for index in indices for arg in ("--index", index)]
    if export:
        flags.append("--export-evidence")
    call(SIM, "batch", "--count", count, "--first-sequence", first, *flags,
         "--out", out, reject=reject)
    return out


def verify(folder, *, pin=PIN, state=None, proof=None, reject=None):
    flags = ["--ingest", state] if state else []
    return call(VERIFY, "batch", "--proof", proof or folder / "proof.cbor", "--trust", pin,
                "--payload", folder / "payload.bin", "--metadata-uri-file", folder / "uri.bin",
                *flags, reject=reject)


def flip(value):
    if isinstance(value, bytes):
        return bytes([value[0] ^ 1]) + value[1:]
    return value ^ 1


def check_proof(tmp, folder, pin):
    # Reconstruct everything except the two signatures independently of Rust.
    keys = digest(encode([b"vertices.network/keys", 1, *pin[-2:]]))
    leaves = [[b"vertices.network/leaf", pin[3], n, 1725000000, 1, 1,
               digest(f"temperature-celsius=21.{n}".encode()),
               digest(f"ipfs://vertices-demo/reading-{n}.json".encode())]
              for n in range(1, 6)]
    encoded = list(map(encode, leaves))
    path = [root(encoded[3:4]), root(encoded[:2]), root(encoded[4:])]
    header = [b"vertices.network/batch", 1, 1, pin[3], 1, keys, 1, 5, root(encoded)]
    raw = (folder / "proof.cbor").read_bytes()
    # The 3309-byte final string has a three-byte CBOR length prefix.
    signatures = [raw[-3312-64:-3312], raw[-3309:]]

    def proof(index=2):
        return encode([encode(leaves[2]), index, path, [encode(header), *signatures]])

    assert proof() == raw
    assert (folder / "evidence.cbor").read_bytes() == encode([encode(header), *signatures])
    altered = tmp / "invalid.cbor"

    def reject(data):
        altered.write_bytes(data)
        verify(folder, proof=altered, reject="hybrid proof")

    for group in (leaves[2], header, path, signatures):
        for i, original in enumerate(group):
            group[i] = flip(original)
            reject(proof())
            if group is signatures:
                group[i] = original[:-1]
                reject(proof())
            group[i] = original
    for data in (proof(3), raw[:-1], raw + b"\0", b"\xa0"):
        reject(data)
    for name in ("payload.bin", "uri.bin"):
        file = folder / name
        original = file.read_bytes()
        file.write_bytes(original + b"\n")
        verify(folder, state=tmp / "unused", reject="ContentMismatch")
        file.write_bytes(original)
    assert not (tmp / "unused").exists()


def check_policy(tmp, folder, pin):
    other = tmp / "other.cbor"
    # A range ending at the disclosed sequence still excludes the last two leaves.
    for field, value in [(3, flip(pin[3])), (4, 2), (6, 3), (7, 2),
                         (8, flip(pin[8])), (9, flip(pin[9]))]:
        changed = pin.copy()
        changed[field] = value
        other.write_bytes(encode(changed))
        verify(folder, pin=other, reject="verification failed")
    retired = pin.copy()
    retired[7] = 1
    other.write_bytes(encode(retired))
    verify(folder, pin=other)
    verify(folder, pin=other, state=tmp / "unused", reject="only active")
    assert not (tmp / "unused").exists()


def check_ingestion(tmp, folder):
    ledger = tmp / "ledger"
    assert "new batch" in verify(folder, state=ledger)
    assert "additional disclosure" in verify(folder / "index-4", state=ledger)
    saved = ledger.read_bytes()
    verify(folder, state=ledger, reject="duplicate")
    verify(simulate(tmp / "resigned", 5, 2), state=ledger, reject="duplicate")
    verify(simulate(tmp / "conflict", 4, 0), state=ledger, reject="conflicting")
    for first in (3, 7):
        verify(simulate(tmp / str(first), 5, 1, first=first), state=ledger, reject="overlaps")
    assert ledger.read_bytes() == saved
    next_batch = simulate(tmp / "next", 1, 0, first=6)
    verify(next_batch, state=tmp / "fresh", reject="pinned sequence")
    assert not (tmp / "fresh").exists()
    assert "new batch" in verify(next_batch, state=ledger)
    assert "additional disclosure" in verify(folder / "index-0", state=ledger)
    assert "historical" in verify(folder)
    for damaged in (b"", saved[:-1], saved[:-1] + flip(saved[-1:]), flip(saved)):
        ledger.write_bytes(damaged)
        verify(next_batch, state=ledger, reject="ingestion")
        assert ledger.read_bytes() == damaged


def check_singleton(tmp, folder):
    values = dict(line.split(": ", 1) for line in call(SIM).splitlines() if ": " in line)
    payload = tmp / "temperature.bin"
    payload.write_bytes(b"temperature-celsius=21.5")
    args = ["--public-key", values["ed25519_public_key"], "--metadata-uri", values["metadata_uri"],
            "--device-id", values["device_id"], "--payload", payload]
    proof = ["--canonical-cbor", values["canonical_cbor"]]
    report = call(VERIFY, *args, *proof)
    assert f"content_hash={values['content_hash']}" in report
    for option, altered, error in (("--device-id", "00" * 16, "device ID"),
                                   ("--metadata-uri", "changed", "metadata URI"),
                                   ("--public-key", "00" * 32, "Ed25519")):
        wrong = args.copy()
        wrong[wrong.index(option) + 1] = altered
        call(VERIFY, *wrong, *proof, reject=error)
    payload.write_bytes(b"temperature-celsius=21.6")
    call(VERIFY, *args, *proof, reject="payload does not match")
    call(VERIFY, *args, "--canonical-cbor", (folder / "proof.cbor").read_bytes().hex(),
         reject="invalid canonical envelope")
    singleton = tmp / "singleton.cbor"
    singleton.write_bytes(bytes.fromhex(values["canonical_cbor"][2:]))
    verify(folder, proof=singleton, reject="hybrid proof")


def main(tmp):
    pin = enrollment()
    assert encode(pin) == PIN.read_bytes()
    folder = simulate(tmp / "demo", 5, 2, 4, 0, export=True)
    assert {p.name for p in folder.iterdir()} == {
        "proof.cbor", "payload.bin", "uri.bin", "evidence.cbor", "index-4", "index-0"}
    report = verify(folder)
    assert "sequence=3, index=2, count=5" in report and "historical" in report
    check_proof(tmp, folder, pin)
    check_policy(tmp, folder, pin)
    check_ingestion(tmp, folder)
    check_singleton(tmp, folder)
    verify(simulate(tmp / "max", 256, 255))
    simulate(folder, 1, 0, reject="fresh directory")
    for count, index in ((0, 0), (257, 0), (5, 5)):
        simulate(tmp / "invalid", count, index, reject="usage")
    simulate(tmp / "invalid", 2, 0, first=2**64-1, reject="sequence range")
    assert not (tmp / "invalid").exists()
    print("Offline batch CLI, independent CBOR, policy, replay and singleton checks passed")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        main(Path(directory))
