# Storage and publication

A temperature probe can sign a batch even if it has no room to archive it. The device computes the root as readings arrive. An archive keeps the original bytes and can later supply a proof for any one reading.

```mermaid
sequenceDiagram
    participant D as Device
    participant G as Gateway
    participant A as Archive
    participant V as Verifier
    D->>G: Stream readings
    G->>A: Store original bytes
    D->>A: Signed evidence via gateway
    A->>V: Reading and proof
```

## Follow one batch

This is a deployment pattern you can build around the SDK. Your application chooses the transport, storage providers and replication policy. The SDK supplies the common record format, signing and verification primitives.

1. **Stream each reading.** Feed the same record to the [accumulator](accumulator.md) and to your transport. Send the original payload, URI bytes and all fields needed to reproduce the leaf. The archive can display incoming readings as pending.
2. **Confirm storage.** Have the archive acknowledge durable storage under your replication policy. For example, two independent nodes could each confirm the same record before the device discards it. Keep a retry buffer for unacknowledged records.
3. **Close and sign.** The device signs the header it computed locally. Preserve the exact signed evidence with the archived leaves. A receiver can rebuild the root and check both signatures against independently enrolled keys.
4. **Publish verified readings.** Make the batch available to authorized readers after verification. Bind the acknowledgement to the exact sealed bytes. If delivery fails, retry those bytes. The receiver should [recognize duplicates](replay.md) even after a restart.

## Export signed evidence

Run this example in the development shell with a fresh output directory.

```sh
cargo run --locked -p vertices-sim -- batch --count 5 --index 2 \
    --export-evidence --out target/archive-example
```

Alongside the [three disclosure files](quickstart.md#inspect-the-files), `evidence.cbor` contains the exact signed batch header and both signatures. The proof already includes that evidence. The extra file lets an archive store the shared evidence once per batch. A fresh signature can change these bytes, so keep the original file for retries.

This command exports one disclosure. To generate proofs for other readings later, retain the complete ordered set of canonical leaves along with the signed evidence. Keep the corresponding payload and URI bytes to disclose each reading.

## When can the device delete a batch?

Suppose a device sends readings 1–8 and loses the reply. The receiver may have stored all eight. The device keeps its sealed batch and retries the same bytes until it verifies a signed acknowledgement (ACK).

The host library `vertices-receiver` works independently of the transport. Create a private directory once with `Receiver::create` and an independently trusted enrollment. After a restart, use `Receiver::open` to recheck the archived batches. A missing directory is an error.

1. Use `vertices_receiver::encode` to bundle the signed evidence with the ordered leaves, payloads and URI bytes. The local record limit is 16 MiB.
2. `Receiver::accept` checks both device signatures, the enrollment and the entire sequence. It hashes each payload and URI and rebuilds the Merkle root.
3. The receiver syncs one immutable file per batch before signing the receipt. An identical retry gets another receipt. A different batch covering committed sequences is a conflict. If reading 9 was expected and 17 arrives, the receiver reports a gap and waits for 9.
4. The device calls `vertices_crypto::receipt::verify` (feature `software`) with the pinned receiver public key, its original evidence and the 64-byte signature. Only pass the returned digest to [the journal](storage.md#retry-the-same-batch) after verification succeeds.

The receiver uses a separate **classical Ed25519 key** to sign `vertices.network/delivery-ack/v1` followed by the raw SHA-384 digest of the evidence. The device evidence remains hybrid. A receipt says the receiver accepted a batch. It cannot guarantee future availability or replication.

Use one writer and one directory per device epoch on a trusted local filesystem with locking, hard links and directory sync. Restart checks every stored batch. Protect the archive against deletion or rollback separately. A restored older directory cannot detect a missing suffix on its own.

## Verify one reading later

Suppose an auditor asks for reading 42. The archive builds an inclusion proof from its retained leaves. The auditor checks the payload and URI bytes, reconstructs the root and verifies both signatures under the enrolled keys. The archive can withhold data, so test retrieval from a second replica before relying on redundancy.

## Choose a transport

The [Zenoh demo](embedded.md#direct-zenoh-telemetry) illustrates one way to carry readings. Its topic, framing and connection handling belong to the adapter. The SDK core has no Zenoh dependency. The current [ESP32-C6 demo](embedded.md#esp32-c6-pico-live-demo) buffers eight samples and sends a sealed frame together. Its viewer demonstrates verification. Durable delivery and replicated storage remain application responsibilities.

For another transport, your application could publish to MQTT, upload over HTTP or hand records to a local journal. Preserve the canonical bytes across adapters.

## Plan for interruptions

Select [device storage and recovery](storage.md) independently of the archive and transport.

| Failure | Design choice |
| --- | --- |
| Archive unreachable | Buffer locally, pause collection or explicitly account for lost samples. |
| Device resets before signing | Recover the batch from a [durable journal](batch.md#power-loss-on-nor-flash) or treat the unsigned readings as pending. The accumulator in RAM disappears on reset. |
| Acknowledgement lost | Resend the original signed evidence. Confirm the receiver stores each reading only once. |
| One replica loses a reading | Retrieve it from another replica and verify the proof before use. |
