# Hybrid signing and trusted enrollment

Suite 1 requires **both** strict Ed25519 and pure ML-DSA-65 with an empty context. Both providers receive the same canonical [batch header](batch.md#wire-format) byte slice. The SDK performs no prehash or message transformation. A valid signature authenticates a device statement. Sensor accuracy, sample freshness, secure boot and on-chain publication require separate evidence.

For an introduction, [compare classical and post-quantum signatures](post-quantum.md) and try [the hybrid signature rule](signatures.md#try-the-hybrid-rule).

## Run the checks

Inside `nix develop`, run the following commands without a wallet, RPC connection or hardware.

```sh
cargo test -p vertices-crypto-host --features software
just test crypto
just test core
```

The [host integration tests](../crates/vertices-crypto-host/tests/hybrid.rs) sign five readings and verify the third using three sibling hashes. They also cover replay of sealed evidence after a restart. The independent check uses OpenSSL 3.5 or later to verify each signature against the exact header and reject an altered header. The original single-reading commands require suite 0. Both `batch` commands require suite 1.

## Offline selective disclosure

The simulator signs a header covering five leaves. To check reading 3, the verifier hashes its canonical leaf and combines it with three sibling hashes in the order shown. The proof omits the other four payloads. Low-entropy readings may still be guessable from hashes and known metadata.

```mermaid
flowchart TD
    L["Disclosed leaf 3"] --> H3["Hash of leaf 3"]
    H3 --> H34["Hash of leaves 3–4"]
    H4["1 · Hash of leaf 4"] --> H34
    H12["2 · Hash of leaves 1–2"] --> H14["Hash of leaves 1–4"]
    H34 --> H14
    H14 --> Root["Reconstructed SHA-384 root"]
    H5["3 · Hash of leaf 5"] --> Root
    Root --> Check{"Matches signed root?"}
    Header["Batch header"] --> Check
    Header --> Verify["Verify Ed25519 and ML-DSA-65"]
    Pin["Pinned device keys"] --> Verify
    classDef sibling fill:#fff1d6,stroke:#9a6400,color:#452d00
    class H4,H12,H5 sibling
```

The three highlighted hashes come from the proof. The verifier derives their left or right positions from the index and count. Acceptance requires a matching root, both signatures, a valid enrollment and exact payload and URI hashes. [Base anchoring](batch-anchor.md) adds an optional event check.

Run `just demo batch` for one proof. To disclose two readings from the same five-reading batch, use a fresh output directory and zero-based indices. The first index goes directly under the output directory. Each additional index gets its own subdirectory.

```sh
cargo run -p vertices-sim -- batch --count 5 --index 2 --index 4 --out target/demo

verify_reading() {
    dir="$1"
    shift
    cargo run -p vertices-verify -- batch \
        --proof "$dir/proof.cbor" --trust tests/fixtures/device.cbor \
        --payload "$dir/payload.bin" --metadata-uri-file "$dir/uri.bin" "$@"
}

verify_reading target/demo
verify_reading target/demo --ingest target/demo/ledger
verify_reading target/demo/index-4 --ingest target/demo/ledger
```

The third reading has sequence 3 and a 3,830-byte proof with three sibling hashes. The fifth needs only one sibling. Each proof includes the signed header. Keep the payload and URI files byte-exact, including any final newline. The verifier never fetches the URI. It reports `anchor: unchecked (offline)`. Neither signature establishes sensor accuracy or when the reading was captured.

The [fixture generator](../tests/demo_pin.py) derives the public keys independently using OpenSSL. Run `python3 -B tests/demo_pin.py` to regenerate the test enrollment. The two simulator seeds are public, so anyone can sign for this identity. The ML-DSA signature can change between runs. Keep this identity out of production trust stores.

### Historical checks and ingestion

Without `--ingest`, the verifier checks historical evidence and leaves no state. It accepts repeated proofs within the pinned epoch's policy. With `--ingest FILE`, it additionally requires an active epoch and tracks one device per ledger.

- Use a new path for the first batch. Its range must start at the pin's first sequence. The first verified reading reserves the whole signed range, even if other readings remain undisclosed.
- Submit each index once. Further readings from the same authenticated header are allowed even after newer batches arrive. Repeating an index fails, including after re-signing the header.
- New ranges must be contiguous. To continue the example, simulate another batch with `--first-sequence 6` and a new output directory. Gaps, overlaps and conflicting headers fail.

The demo locks and scans the append-only file on each admission. A digest chain detects damaged records. Protect the file and pin against replacement, deletion and rollback. Restoring an old ledger can make a replay look new. This check establishes sequence continuity relative to local history, not wall-clock freshness.

## Pin a record

Obtain the record through a separately authenticated provisioning channel. Pin its bytes in locally protected storage. Load and validate pins independently of any evidence supplied by a gateway. Decoding a record only checks its syntax and field constraints. Never enroll a record supplied alongside a proof merely because the proof verifies under it.

`Enrollment` uses the same deterministic CBOR subset as the batch. The record is a ten-element array.

```text
[b"vertices.network/enrollment", 1, 1, device_id, epoch,
 first_sequence, last_sequence, status, ed_public, pq_public]
```

The two integers after the domain are the record format and suite. The device ID is 16 bytes, epoch is u32, the inclusive sequence range is positive u64, and the raw public keys are 32 and 1,952 bytes. The maximum record length is 2,062 bytes. Keep the input buffer alive while using the decoded public keys.

| Status | New signatures | Historical verification |
|---|---|---|
| 0 Active | Allowed within range | Allowed within range |
| 1 Retired | Rejected | Allowed within final range |
| 2 Revoked | Rejected | Rejected for the entire epoch |

Use `TrustStore::new` with a small local slice of decoded records. Within one device, epochs must be unique, sequence ranges must increase without overlap and only the newest epoch can be active. A gap authorizes no readings. The store recomputes the key set ID from both pinned public keys and authorizes the **entire** signed range, even when only one reading is disclosed.

## Sign and verify

1. Derive `Keys` from the active enrollment using `keys()`. Collect leaves using `Batch` or the host journal. Flush before rotating keys.
2. Call `SigningBuffer::sign` with the frozen header, active pin and both signing handles. It rejects mismatched signer identities and clears the signature buffers on failure. Only successful calls return borrowed evidence.
3. Before publication, use `TrustStore::verify_evidence` with a trusted verifier implementation. Encode the evidence and persist it with `Journal::seal`. The journal checks structure and header binding. Its storage API cannot authorize a signature. Retry the stored bytes after transport failure. Re-signing could change the randomized ML-DSA signature.
4. To verify a reading, call `TrustStore::verify_proof` with proof bytes, the original payload, exact URI bytes and `HostVerifier`. This checks canonical encoding, device and sequence binding, inclusion, enrollment policy, both signatures and both content hashes. Use the returned leaf's device ID to select the application subject. Never fall back to suite 0 on failure.

The following operations require an external authority. The SDK does not implement a remote provisioning service.

- **Enrollment.** An operator or manufacturer authority authenticates the device and proof of possession of both keys, allocates a unique device ID and initial range, and distributes the pin through a channel independent of the observation keys. Protect pin updates against rollback.
- **Planned rotation.** Finish and acknowledge the old batch. Use a trusted sequence checkpoint to set the final authorized sequence. Retire the old epoch and atomically install the next epoch starting at the checked successor. Retain the old record. Exhaustion of u64 requires a newly enrolled identity.
- **Compromise and recovery.** Revoke the affected epoch before admitting new readings. The verifier rejects that entire epoch. A separately authorized recovery process must authenticate the replacement keys, reconcile the durable sequence checkpoint, and publish a fresh epoch. Any historical exception needs a separately trusted receipt or log ordering established before compromise. A device timestamp or a claimed sequence alone cannot date a compromise. Fail closed if ordering or pin freshness cannot be established.

## Provider choice and limits

The host crate uses [aws-lc-rs 1.19.0](https://docs.rs/aws-lc-rs/1.19.0/aws_lc_rs/signature/index.html) with `aws-lc-sys 0.47.0` for ML-DSA-65 and `ed25519-dalek 2.2.0` for strict Ed25519 verification. The AWS-LC API supports raw keys, pure signing and caller-supplied output. Its native implementation allocates internally. Default AWS-LC features are disabled and the `non-fips` provider is selected. Host signing handles and reproducible test identities require the `software` feature. ML-DSA signing uses the provider's randomness even for a fixed test identity.

The [NIST cases](../crates/vertices-crypto-host/tests/fixtures/README.md) cover one key generation, one accepted signature and one rejected signature. These checks exercise [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final) behavior. They confer no module certification. [AWS-LC](https://github.com/aws/aws-lc) reports formal verification of selected components. We have no independent audit covering this exact build, Rust adapter, protocol or MCU deployment. The Rust wrapper declares `ISC AND (Apache-2.0 OR ISC)`. The native package also includes Apache-2.0, MIT, BSD-3-Clause and other component terms. Preserve the upstream notices on redistribution.

On `thumbv8m.main-none-eabi` with Rust 1.99.1 the caller-owned signing buffer is 3,533 bytes, the batch state is 544 bytes, and decoded proof and enrollment views occupy 680 and 48 bytes respectively. Borrowed wire bytes, public key storage, stack frames and provider scratch memory are additional. These compiler layout sizes are not peak RAM measurements. The device-side interfaces remain allocation-free. The optional [portable signer and verifier](embedded.md#select-an-sdk-memory-mode) build the bundled mldsa-native C sources without linking the AWS-LC runtime. The [platform guide](embedded.md) covers POSIX, Embassy, Zephyr, historical board measurements and remaining release checks.
