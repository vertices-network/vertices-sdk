# Optional Base batch anchoring

A device signs one header with Ed25519 and ML-DSA-65. The publisher can anchor that signed evidence once for all readings in the batch. Each verifier can check one disclosed reading against the same event.

```mermaid
sequenceDiagram
    participant D as Device
    participant P as Publisher
    participant R as Base registry
    participant V as Verifier
    D->>P: Signed header and archived leaves
    P->>P: Retain evidence and hash its canonical CBOR
    P->>R: commitBatch with digest and sequence range
    R->>R: Check sender, epoch and next sequence
    R-->>V: BatchCommitted log
    P-->>V: One proof, payload and URI
    V->>V: Verify signatures and inclusion with pinned keys
    V->>V: Compare evidence digest, range and log origin
```

See [storage and publication](publication.md) for the roles of the device, archive and publisher.

## Run locally

Inside `nix develop`, run `just contract test` for the registry lifecycle and `just test anchor` for the [cross-language test](../tests/batch_anchor.py). The latter executes Rust-generated calldata in Base Forge, checks the actual EVM event for two readings and models competing block hashes with synthetic values. It also demonstrates how an authorized submitter can anchor invalid evidence that the verifier rejects. Neither command broadcasts a transaction.

To keep the files, use a fresh directory.

```sh
cargo run -p vertices-sim -- batch --count 5 --index 2 --index 4 --anchor --out target/anchored
openssl dgst -sha256 target/anchored/evidence.cbor
```

Alongside the [disclosures](hybrid.md#offline-selective-disclosure), the simulator writes two files at the top level.

| File | Contents | Destination |
| --- | --- | --- |
| `evidence.cbor` | Exact CBOR array of header bytes, Ed25519 signature and ML-DSA-65 signature | Retain off-chain with the canonical leaves |
| `commit.bin` | 164 bytes of ABI calldata for `commitBatch(bytes16,bytes32,uint32,uint64,uint16)` | An authorized EVM submitter |

The arguments are device ID, **SHA-256 of the entire evidence file**, epoch, first sequence and count. The signed header retains all 48 bytes of the SHA-384 root. The 32-byte anchor uses a separate hash with a shorter digest and its own collision-resistance assumption. Different disclosures share the evidence. Re-signing the same header can change the evidence digest because ML-DSA signing uses randomness.

## Cut over a device

[VerticesAttestationRegistryV2](../contracts/src/VerticesAttestationRegistryV2.sol) is a new contract version. The CBOR encoding is unchanged. The existing public deployment scripts still target the original contract. A new deployment starts with empty state and does not import history from another contract.

1. Register a device and its EVM submitter. Epoch zero allows singleton commitments, starting at sequence 1.
2. Flush pending observations. Provision the hybrid keys and allowed range independently. The owner calls `activateBatchEpoch(deviceId, epoch, firstSequence)` with a positive epoch and the next unused sequence. Use sequence 1 to start directly in batch mode. After a singleton at sequence 1, use sequence 2.
3. This permanently closes the singleton path for that device on this registry. Each batch starts at the shared cursor plus one and advances it by 1–256. The registry rejects gaps, overlaps, overflow and any epoch other than the active one.
4. To rotate the hybrid keys, finish pending batches, update the pins and activate a strictly higher epoch at the agreed boundary. A competing transaction that changes the boundary invalidates the activation. EVM submitter rotation is independent. Revocation is permanent.

The registry checks the EVM sender and ordering. The owner controls epoch changes, and the verifier trusts separately provisioned device keys. A compromised submitter can consume sequence numbers with arbitrary digests and block legitimate publication. Rotate or revoke the submitter, reconcile the range with the operator and retain the original signed evidence. Never silently resequence readings.

## Compare an event offline

Obtain a successful receipt on the intended chain from a trusted source. Pin the registry address and authorized submitter at the event height independently. Obtain the canonical block hash for that height separately. A log and its own block hash alone cannot establish chain membership.

Extract one `BatchCommitted` log from the receipt, preserving the emitter, block hash, removal flag, four topics and data. For example, with `LOG_INDEX` set to the event's zero-based position in the receipt's logs array, use the following commands.

```sh
jq -er --argjson i "$LOG_INDEX" '
  select(.status == "0x1") | .logs[$i] |
  [.address, .blockHash, .removed, .topics[], .data] | @tsv
' receipt.json > event.tsv

cargo run -p vertices-verify -- batch \
  --proof target/anchored/proof.cbor --trust tests/fixtures/device.cbor \
  --payload target/anchored/payload.bin --metadata-uri-file target/anchored/uri.bin \
  --anchor-log event.tsv --registry "$REGISTRY" --submitter "$SUBMITTER" \
  --canonical-block "$CANONICAL_BLOCK"
```

The verifier first authenticates the disclosure. It reconstructs the exact evidence and compares the expected log, including ABI padding. A removed log, mismatched block, wrong emitter, sender, digest or range fails before any optional ingestion update. A match means the supplied event agrees with the proof. The offline CLI cannot authenticate RPC responses, verify receipt inclusion or establish finality. If ingestion depends on settlement, wait for that independent check before passing `--ingest`.

## Handle pending and orphaned events

Keep chain status separate from the local ingestion ledger. Record the chain ID, registry, block number and hash, transaction hash and log index. Recheck the block at its height before marking an event final under the application's settlement policy.

If a block changes or a log is removed, discard the pending match and query the canonical cursor and epoch again. If the range is still available, retry the same sealed bytes. If another commitment won, compare its event before accepting it. Escalate a conflict. An orphaned event leaves the device signatures independently verifiable.

Keep the [journal](batch.md#batch-lifecycle-and-host-recovery) pending until the required confirmation. Its local acknowledgement uses SHA-384 of the sealed bytes. Archive those bytes and leaves for later retrieval by device and first sequence. The event alone cannot recover them.
