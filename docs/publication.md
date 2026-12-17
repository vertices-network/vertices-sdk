# Storage and publication

A temperature probe can sign a batch even if it has no room to archive it. In this design, the device computes the root, independent storage nodes keep the readings, and a publisher can record one commitment per batch on Base.

```mermaid
sequenceDiagram
    participant D as Device
    participant A as Replicas
    participant P as Publisher
    participant B as Base
    D->>A: Stream readings
    D->>A: Signed evidence at close
    A->>P: Exact evidence bytes
    P->>B: Optional commitment
```

## Follow one batch

This is a deployment pattern you can build around the SDK. Your application chooses the transport, storage providers and replication policy. The SDK supplies the common record format, signing and verification primitives.

1. **Stream each reading.** Feed the same record to the [accumulator](accumulator.md) and to your transport. Send the original payload, URI bytes and all fields needed to reproduce the leaf. The archive can display incoming readings as pending.
2. **Confirm storage.** Have the archive acknowledge durable storage under your replication policy. For example, two independent nodes could each confirm the same record before the device discards it. Keep a retry buffer for unacknowledged records.
3. **Close and sign.** The device signs the header it computed locally. Preserve the exact signed evidence with the archived leaves. A receiver can rebuild the root and check the signatures against its independently enrolled keys.
4. **Publish if needed.** An authorized publisher can submit the SHA-256 digest of the complete signed evidence, device ID, epoch, first sequence and count to the [Base registry](batch-anchor.md). One transaction can cover up to 256 readings. Only the publisher needs to submit a transaction.

## Verify one reading later

Suppose an auditor asks for reading 42. Any archive with the original leaves and signed evidence can build a proof. The auditor checks the payload and URI bytes, reconstructs the root and verifies both signatures under the enrolled keys. If publication matters, the auditor also [checks the event](batch-anchor.md#compare-an-event-offline).

The registry checks the submitter and sequence range. A matching event records a commitment to the evidence. It cannot recover a lost measurement or establish that a storage provider will keep serving it. Replicate the data, test retrieval and protect access to private readings.

## Choose a transport

The [Zenoh demo](embedded.md#direct-zenoh-telemetry) illustrates one way to carry readings. Its topic, framing and connection handling belong to the adapter. The SDK core has no Zenoh dependency. The current [ESP32-C6 demo](embedded.md#esp32-c6-pico-live-demo) buffers eight samples and sends a sealed frame together. It has no replicated archive or automatic blockchain publisher.

For another transport, your application could publish to MQTT, upload over HTTP or hand records to a local journal. Preserve the canonical bytes across adapters. When retrying a delivery, resend the same bytes and let the receiver [recognize duplicates](replay.md).

## Plan for interruptions

| Failure | Design choice |
| --- | --- |
| Archive unreachable | Buffer locally, pause collection or explicitly account for lost samples. |
| Device resets before signing | Recover the batch from a [durable journal](batch.md#power-loss-on-nor-flash) or treat the unsigned readings as pending. The accumulator in RAM disappears on reset. |
| Publisher offline | Keep the exact signed evidence and retry publication later. Device signatures remain independently verifiable. |
| One replica loses a reading | Retrieve it from another replica and verify the proof before use. |
