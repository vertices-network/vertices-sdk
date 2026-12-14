"""Cross-check Rust batch exports with logs produced by the local Base EVM."""
import json
import os
import shutil
from hashlib import sha256
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory

from batch_demo import PIN, SIM, VERIFY, call, flip

# Forge returns real EVM events but no RPC block metadata. Model the caller's
# independent block check with two distinct, synthetic fork hashes.
BLOCK = "0x" + "ab" * 32
FORK = "0x" + "cd" * 32
SUBMITTER = "0x" + "00" * 18 + "1234"


def forge(calldata):
    env = dict(os.environ, VERTICES_TEST_CALLDATA="0x" + calldata.hex())
    result = run(["base-forge", "test", "--root", "contracts", "--offline",
                  "--use", shutil.which("solc"), "--match-test", "testDemoCalldata",
                  "--json", "-vv"], capture_output=True, env=env, text=True, timeout=60)
    if result.returncode:
        raise AssertionError((result.stdout, result.stderr))
    suite = json.loads(result.stdout)["test/VerticesAttestationRegistryV2.t.sol:VerticesAttestationRegistryV2Test"]
    registration, activation, event = suite["test_results"]["testDemoCalldata()"]["logs"]
    assert registration["address"] == activation["address"] == event["address"]
    return registration["address"], [event["address"], BLOCK, "false", *event["topics"], event["data"]]


def main(tmp):
    demo = tmp / "demo"
    call(SIM, "batch", "--count", 5, "--index", 2, "--index", 4, "--out", demo, "--anchor")
    evidence = (demo / "evidence.cbor").read_bytes()
    calldata = (demo / "commit.bin").read_bytes()
    digest = sha256(evidence).digest()
    assert len(calldata) == 164 and calldata[36:68] == digest
    registry, log = forge(calldata)
    assert log[5] == "0x" + digest.hex()
    log_file = tmp / "event.tsv"
    ledger = tmp / "ledger"

    def check(fields, *, folder=demo, canonical=BLOCK, reject=None):
        log_file.write_text("\t".join(fields) + "\n")
        flags = ["--ingest", ledger] if reject else []
        return call(VERIFY, "batch", "--proof", folder / "proof.cbor", "--trust", PIN,
                    "--payload", folder / "payload.bin", "--metadata-uri-file", folder / "uri.bin",
                    "--anchor-log", log_file, "--registry", registry, "--submitter", SUBMITTER,
                    "--canonical-block", canonical, *flags, reject=reject)

    report = check(log)
    assert "event matched" in report and "finality unchecked" in report
    print(report, end="")
    check(log, folder=demo / "index-4")
    check(log, canonical=FORK, reject="noncanonical block")
    check(log[:-1], reject="anchor:")
    check(log + log, reject="anchor:")
    for index in range(7):
        changed = log.copy()
        changed[index] = "true" if index == 2 else "0x" + flip(bytes.fromhex(log[index][2:])).hex()
        check(changed, reject="anchor:")
    for offset in (31, 63, 95):
        words = bytearray.fromhex(log[-1][2:])
        words[offset] ^= 1
        check(log[:-1] + ["0x" + words.hex()], reject="log mismatch")

    # A submitter can publish arbitrary bytes. Even when the event matches a
    # tampered signature exactly, the verifier must reject the device evidence.
    proof_file = demo / "proof.cbor"
    proof = proof_file.read_bytes()
    assert proof.endswith(evidence)
    damaged = evidence[:-1] + flip(evidence[-1:])
    _, invalid_log = forge(calldata[:36] + sha256(damaged).digest() + calldata[68:])
    check(invalid_log, reject="log mismatch")
    proof_file.write_bytes(proof[:-len(evidence)] + damaged)
    check(invalid_log, reject="hybrid proof")
    assert not ledger.exists()
    print("Rust calldata, Base Forge event, fork and invalid evidence checks passed")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        main(Path(directory))
