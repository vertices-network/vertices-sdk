# Merkle explorer

Select a batch size and a reading. The highlighted path connects the disclosed leaf to the root. Green nodes with dashed connectors show the sibling hashes carried by the proof.

For a guided walkthrough, [rebuild a five-reading tree one step at a time](merkle-trees.md#walk-the-proof) or [watch the device accumulate hashes](accumulator.md#stream-the-readings).

## Reconstruct the root

Try reading 3 of 5, then reading 5. The third reading needs three siblings. The last reading needs only the root of the first four. Large trees group branches outside the path into ranges. Select a range to inspect its first reading.

## Read the bytes

The playground uses `vertices_core::merkle` compiled to WebAssembly. Each example payload is its zero-based index as two big-endian bytes. The sequence starts at one. Each leaf binds the payload and metadata URI digests. The explorer checks inclusion against its computed root. Real acceptance also requires [trusted enrollment and signatures](hybrid.md).

## Size a proof

Batching spreads the cost of [hybrid signing](hybrid.md) across the readings. The device creates one 64-byte Ed25519 signature and one 3,309-byte ML-DSA-65 signature over the same batch header. For a batch of 256, storing the pair once takes 3,373 bytes instead of 863,488 bytes for 256 separately signed readings.

The explorer divides those 3,373 signature bytes by the batch size. A standalone proof includes the entire pair so the recipient can verify it independently. Use the complete proof size when budgeting bandwidth for individual disclosures.

Each sibling adds 48 raw bytes, plus the CBOR byte string prefix. The displayed path size excludes the leaf, index, array headers and signed evidence. A batch of one needs no siblings. The largest path has eight hashes. See the [complete wire bounds](batch.md#tree-and-storage-bounds).
