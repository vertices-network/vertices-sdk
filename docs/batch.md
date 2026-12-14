# Signed Merkle batches

The SDK uses one deterministic CBOR format for a single reading or a batch of up to 256 readings. This replaces the earlier map encoding. Old envelopes and signatures cannot be converted without re-signing. Keep the prior verifier to inspect historical data. Rebuild C clients with the updated header before switching firmware.

## Wire format

Use [RFC 8949 §4.2.1](https://www.rfc-editor.org/rfc/rfc8949#section-4.2.1) deterministic encoding. Each array has the exact field order below. Use definite lengths, shortest unsigned integers and byte strings. The domain literals are ASCII byte strings. Decoders reject unsupported versions and suites, extra fields, indefinite lengths, wrong integer widths and trailing bytes.

```text
leaf = [b"vertices.network/leaf", device_id, sequence, timestamp_s,
        codec_id, codec_version, SHA384(payload), SHA384(metadata_uri_bytes)]
header = [b"vertices.network/batch", 1, suite, device_id, key_epoch,
          key_set_id, first_sequence, count, root]
evidence = [header_bytes, ed_signature, pq_signature]
proof = [leaf_bytes, index, [sibling_hashes...], evidence]
```

Embed the exact encodings of the leaf and header as byte strings. Evidence is a nested array. Feed the exact header bytes directly to each signer. There is no separate prefix or prehash. Hash the raw payload and URI bytes without normalization.

Device IDs are 16 bytes. Sequences are positive u64 values. Timestamps are positive u64 Unix seconds. Codec ID and version are u16. Key epochs are u32. Hashes are 48 bytes. The header covers a nonempty contiguous range whose last sequence fits in u64. The proof index is zero-based and must satisfy `sequence = first_sequence + index` and `index < count`.

### Suite policy

Select the expected suite from trusted application policy before decoding. Never retry a failed hybrid proof as a single-key proof.

- **0 — Registered Ed25519.** Used by the single-observation registry, the original CLI commands and the C adapter. Count is 1, epoch is 0, the 48-byte key set field is all zeroes and the PQ byte string is empty. The registry event supplies the trusted Ed25519 key. The 64-byte signature covers the singleton header. The registry receives SHA-256 of the entire encoded singleton proof for its bytes32 event field.
- **1 — Hybrid.** Requires a 64-byte Ed25519 signature and a 3,309-byte ML-DSA-65 signature. The key set ID is `SHA384(CBOR([b"vertices.network/keys", 1, ed_pk, pq_pk]))` for 32-byte and 1,952-byte public keys respectively. Both CLI `batch` commands require this suite. The [hybrid provider](hybrid.md) signs and verifies the exact header in pure ML-DSA mode with an empty context. Verifiers must pin the enrollment independently. The [optional Base anchor](batch-anchor.md) commits to the complete evidence array.

A successful `Proof::decode` checks the encoding, device, sequence, path and root. Before trusting the reading, check the key set and epoch against enrollment, verify every required signature, and compare the payload and URI digests. A proof alone establishes neither freshness nor sensor accuracy.

### Tree and storage bounds

Hash leaves with SHA-384 over `0x00 || leaf_bytes` and parents over `0x01 || left || right`. Split each subtree at the greatest power of two strictly below its leaf count. Siblings run bottom-up. For index 2 of five, provide the hash of leaf 3, the root of leaves 0–1, then the hash of leaf 4. Authenticate the count even when two different counts imply identical paths.

| Object | Maximum bytes |
|---|---:|
| Canonical leaf | 164 |
| Singleton signing input | 154 |
| Singleton proof | 393 |
| Hybrid signing input | 160 |
| Hybrid evidence | 3,541 |
| Hybrid proof including eight siblings | 4,111 |

The core borrows signatures and uses caller-owned output buffers. Discard partial output on errors. Regenerate unsigned vectors with `python3 crates/vertices-core/tests/fixtures/generate.py`. Each hex file contains the last leaf and header for that batch size. Test signatures used for envelope sizing are inert bytes.

## Batch lifecycle and host recovery

`Batch` accepts a single device, key set and contiguous sequence range. Use `DEFAULT_DEADLINE_SECS` (60 seconds) or an explicit positive interval. Pass monotonic seconds to `push` and call `poll` on timer ticks even when the sensor is idle. The timer starts at the first successful append. Flush immediately at 256 leaves, sequence exhaustion, explicit close, deadline or rotation. Finish the old batch with its original keys before switching. A rejected reading stays with the caller for retry.

`vertices-spool` is a host implementation for one device per journal. It requires a separate trusted `Checkpoint` implementation. Provision `Head::initial(device, first_sequence)` once. The checkpoint must atomically compare and advance the revision and digest on rollback-resistant storage. Never reconstruct a lost checkpoint from the log. The in-memory checkpoint in the tests is unsuitable for production.

1. Open a journal on a filesystem with exclusive file locking and durable sync. Supply the original device and starting sequence at every open. Archive payloads and URI bytes separately if needed for disclosure.
2. Call `append` for each leaf. Release the caller's copy after success. Each record stores the epoch, key set ID and canonical leaf. An append returning true requires a flush. Call `poll` when idle or changing keys.
3. Obtain the frozen header with `flush` or `poll`. Pass its exact encoding to the trusted signing layer. Call `seal` with the resulting evidence. It must match the frozen header. The journal checks structure and binding, leaving cryptographic validation to the signing layer.
4. Publish only the bytes returned by `pending_publication`. Reuse them after failures. Acknowledge the SHA-384 digest of those exact bytes after confirmation. The receiver must handle repeat deliveries if a crash interrupts acknowledgement. The next batch can then start. Retrieve historical leaves and evidence by starting sequence with `archived_batch`.

The journal writes a big-endian u16 length followed by a tagged record, syncs the file and advances the trusted checkpoint. The digest chain covers the previous digest and the complete tagged record. Reopening checks every record and freezes a partially collected batch because elapsed monotonic time cannot be recovered. An interrupted write, checkpoint mismatch or rollback blocks further processing until trusted recovery. The journal retains the entire history and scans it on open and archive lookup. Plan storage capacity accordingly.
