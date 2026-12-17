# Sign at the source. Verify anywhere.

A sensor reading can change hands many times. The Vertices SDK lets a device sign what it recorded so anyone with the device’s trusted public keys can check its origin and integrity, even offline.

## Can you trust this temperature reading?

A probe reports **21.5 °C**. A gateway forwards the reading to a cloud archive. A week later, an auditor opens the record. Try changing the value at the gateway and see what the auditor detects.

**Why sign at the source?** TLS protects each connection along the way. A week later, the auditor needs evidence that survives those connections. The probe signs a record containing a fingerprint of the measurement. The auditor can compare it with a fingerprint of the archived bytes, even if they don’t trust the gateway.

This example uses one reading and an Ed25519 demo key. For batches, Vertices pairs Ed25519 with a quantum-resistant signature.

## What can you verify?

- **Which device signed it?** Check the signature against the public keys you enrolled for that device through a trusted channel.
- **Did the reading change?** Check the exact measurement bytes and any metadata reference against the signed record.
- **Can another party check it?** Give them the reading, the reference and the proof. With their own trusted copy of the public keys, they can verify offline.
- **Have we counted it already?** Record accepted sequence numbers in a protected [ledger](replay.md). A copied proof can still have valid signatures.

A faulty probe can sign an inaccurate temperature. Calibration, clock accuracy and the firmware running on the device each need [separate evidence](security.md).

## Where it helps

- **Industrial IoT** *Temperature probe → Cloud archive → Quality auditor* A shipment report says the cargo stayed cool. An auditor can check whether a disputed sample matches what the probe signed. Missing samples still need investigation.
- **Physical AI** *Robot camera → Dataset → Training pipeline* A team can check which enrolled camera signed a frame before adding it to a dataset. The team still needs to assess the labels.
- **Energy** *Meter → Aggregator → Grid operator* An operator can verify one interval reading without requesting every measurement from the household.
- **Weather networks** *Station → Relay → Network operator* A community weather network can spot a relay submitting the same signed sample twice by tracking the station’s sequence numbers.
- **Economy of Things** *Charging station → Usage report → Billing service* A billing service can verify the energy reading behind an invoice. The application handles pricing and payment.

## How verification works

Before the first reading, the verifier needs a trusted association between a device and its public keys. This is called **enrollment**. Follow a reading through a hybrid batch.

1. **Record** The device encodes the temperature as bytes, such as `temperature-celsius=21.5`. It builds a record called a **leaf** with the device ID, sequence number, timestamp, format and separate fingerprints of the reading and [metadata URI](#what-does-the-metadata-uri-point-to).
2. **Batch** The device combines up to 256 leaves into a [Merkle tree](merkle-trees.md). Its **root** is one fingerprint that depends on every reading and its position in the batch.
3. **Sign** The device signs a header containing the root and sequence range with [both keys](signatures.md). Changing a reading changes the root the verifier would compute.
4. **Share** A gateway can store the batch and later send one reading, its URI bytes and a proof. The proof includes the leaf, the hashes needed to rebuild the root and the signed header. The other readings stay with the archive.
5. **Verify** The recipient checks the bytes, rebuilds the root and checks both signatures and the signed range against the enrollment. Before counting a reading, the application checks its replay ledger and applies its own freshness rules.

> ### What does the metadata URI point to?
>
> The **metadata URI** is optional. It can link to the probe’s calibration report. The proof protects the link, so the report itself could change undetected.

## Designed for constrained devices

**256 readings. 434 bytes of accumulator memory.** A device can stream each reading to an archive and keep just the hashes and count needed to compute the root. [Add a reading](accumulator.md#stream-the-readings) to see how the hashes merge.

The Rust core uses fixed buffers and runs without a heap allocator or the Rust standard library (`no_std`). Budget separately for signing, temporary buffers, transport and recovery. See the [embedded guide](embedded.md) and [measurements](benchmarks.md) for your target. The portable ML-DSA provider is experimental.

## Why batch signatures?

[Hybrid signing](hybrid.md) pairs Ed25519 with quantum-resistant ML-DSA-65. The two signatures take **3,373 bytes** together. Sharing that pair across 256 readings brings the average signature storage cost to **13.18 bytes per reading**.

There’s a tradeoff. The first reading waits until the batch closes. Each [standalone proof](merkle.md#size-a-proof) still carries both full signatures and the hashes needed to verify that reading.

## Explore a Merkle proof

Increase the batch size to see the signature cost per reading fall. Select a reading to trace its proof back to the root.

## Learn the concepts

Follow a temperature reading from raw bytes to a decision about whether to count it. All six lessons run in your browser.

1. [Hashes and bytes](hashes.md) — Change one bit and see which of the 384 digest bits change.
2. [Merkle trees](merkle-trees.md) — Rebuild the same root from two different readings.
3. [Merkle accumulator](accumulator.md) — Stream 256 readings and compare memory use as the batch grows.
4. [Post-quantum cryptography](post-quantum.md) — Compare public keys, signatures and the cost of batching.
5. [Digital signatures](signatures.md) — Test what happens when only one signature passes.
6. [Replay protection](replay.md) — Deliver the same proof twice and handle a delayed reading.

## Start building

- [Verify a reading](quickstart.md) with the simulator and two independent signatures.
- [Inspect an observation](inspector.md) byte by byte in your browser.
- [Integrate firmware](embedded.md) with Rust or C and choose a memory configuration.
- [Plan storage and publication](publication.md) for readings that leave the device.
- [Browse the API reference](api.md) for Rustdoc and C headers.
- [Connect an AI agent](agents.md) to the current guides and examples.
