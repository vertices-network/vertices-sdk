# Sign at the source. Verify anywhere.

The Vertices SDK brings quantum-resistant hybrid signatures to embedded devices. Sign up to 256 sensor readings together, then use a Merkle proof to verify one without revealing the rest.

## Explore a Merkle proof

Increase the batch size to see the signature cost per reading fall. Select a reading to trace its proof back to the root.

## Why batch signatures?

[Hybrid signing](hybrid.md) pairs Ed25519 with quantum-resistant ML-DSA-65. The two signatures take **3,373 bytes** together. The device signs a header containing the Merkle root, so one signature pair covers the entire batch.

Across 256 readings, that averages **13.18 bytes per reading** when you store the signatures once. Each [standalone proof](merkle.md#size-a-proof) still carries both full signatures and the hashes needed to verify that reading.

## Start building

- [Verify a reading](quickstart.md) with the simulator and two independent signatures.
- [Inspect an observation](inspector.md) byte by byte in your browser.
- [Integrate firmware](embedded.md) with Rust or C and choose a memory configuration.
- [Connect an AI agent](agents.md) to the current guides and examples.

## How verification works

The device hashes each payload and its metadata URI, then packs the hashes into a canonical leaf. The verifier combines that leaf with the sibling hashes in the proof and checks that the result matches the signed Merkle root.

A verifier needs **one proof, the original payload, the exact URI bytes and independently trusted keys**. It checks the signed range and root before accepting that reading. A [Base event](batch-anchor.md) can provide a separate publication record.

## Implementation status

The reference CLI runs offline. The Rust core uses fixed buffers without an allocator. The portable ML-DSA provider is experimental. Review the [security model](security.md) and [measured resource use](benchmarks.md) before deploying firmware.
