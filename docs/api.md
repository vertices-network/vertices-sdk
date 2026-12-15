# API reference

Open the generated Rustdoc for the libraries built from this checkout. Start with the wire types in `vertices-core`, then pick a signing or verification provider.

## Rust libraries

## C headers

- [Hybrid batches](../crates/vertices-c-ffi/include/vertices_batch.h) exposes fixed buffers for collection, signing and selective proofs. See the [C integration guide](embedded.md#sign-a-batch-from-c).
- [Single observations](../crates/vertices-c-ffi/include/vertices_rust.h) exposes the singleton path.
- [Platform hooks](../crates/vertices-crypto-platform/include/vertices_crypto_platform.h) connect to platform key operations.

## Solidity contracts

The [original registry](../contracts/src/VerticesAttestationRegistry.sol) records singleton commitments. [Registry V2](../contracts/src/VerticesAttestationRegistryV2.sol) supports a one-way transition to batch epochs. Read the [cutover guide](batch-anchor.md#cut-over-a-device) before changing a device.

## Test vectors

The [unsigned CBOR vectors](../crates/vertices-core/tests/fixtures/) contain a canonical leaf and header for each batch size. The [fixture generator](../crates/vertices-core/tests/fixtures/generate.py) is independent of the Rust encoder.
