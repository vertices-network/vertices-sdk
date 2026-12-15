# Merkle explorer

Select a batch size and a reading. The highlighted path connects the disclosed leaf to the root. Green nodes with dashed connectors show the sibling hashes carried by the proof.

## Reconstruct the root

Try reading 3 of 5, then reading 5. The third reading needs three siblings. The last reading needs only the root of the first four. Large trees group branches outside the path into ranges. Select a range to inspect its first reading.

## Read the bytes

The playground uses `vertices_core::merkle` compiled to WebAssembly. Each example payload is its zero-based index as two big-endian bytes. The sequence starts at one. Each leaf binds the payload and metadata URI digests. The explorer checks inclusion against its computed root. Real acceptance also requires [trusted enrollment and signatures](hybrid.md).

## Size a proof

Each sibling adds 48 raw bytes, plus the CBOR byte string prefix. The displayed path size excludes the leaf, index, array headers and signed evidence. A batch of one needs no siblings. The largest path has eight hashes. See the [complete wire bounds](batch.md#tree-and-storage-bounds).
