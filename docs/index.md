# Vertices SDK

Sign sensor readings on a device and verify them anywhere. With Vertices, you can share a single reading from a batch while keeping the other payloads private.

## Explore a Merkle proof

Select a reading to see which hashes a verifier needs to reconstruct the root.

## Start building

- [Verify a reading](quickstart.md) with the simulator and two independent signatures.
- [Inspect an observation](inspector.md) byte by byte in your browser.
- [Integrate firmware](embedded.md) with Rust or C and choose a memory configuration.
- [Connect an AI agent](agents.md) to the current guides and examples.

## How verification works

The device hashes each payload and its metadata URI, then packs the hashes into a canonical leaf. A batch groups up to 256 leaves under one Merkle root. In hybrid mode the device signs the same header with Ed25519 and ML-DSA-65.

A verifier needs **one proof, the original payload, the exact URI bytes and independently trusted keys**. It checks the signed range and root before accepting that reading. A [Base event](batch-anchor.md) can provide a separate publication record.

## Implementation status

The reference CLI runs offline. The Rust core uses fixed buffers without an allocator. The portable ML-DSA provider is experimental. Review the [security model](security.md) and [measured resource use](benchmarks.md) before deploying firmware.
