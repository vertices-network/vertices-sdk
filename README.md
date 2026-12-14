# Vertices SDK

Vertices devices commit sensor readings to a SHA-384 Merkle tree and sign the canonical CBOR batch header. The current simulator and Base registry handle one reading per Ed25519 signature. The Rust SDK signs and verifies multi-reading proofs with [Ed25519 and ML-DSA-65](docs/hybrid.md) using locally pinned device keys.

The [batch format](docs/batch.md) replaces the old map encoding. Rebuild C callers with the new buffer limits. The existing Base contract still records a 32-byte SHA-256 commitment to the singleton proof. Verify the signature locally using the key recorded in the event.

## What this repository provides

- `vertices-core`: allocation-free canonical-CBOR observation envelopes and hashing primitives for constrained devices.
- `vertices-spool` stores canonical leaves and sealed evidence in a [recoverable host journal](docs/batch.md#batch-lifecycle-and-host-recovery). It requires a trusted external checkpoint.
- `vertices-crypto` coordinates both signatures and checks device enrollment, epochs, sequence ranges and revocation without allocating.
- `vertices-crypto-host` provides desktop verification and a feature-gated software signer for testing.
- `VerticesAttestationRegistry`: a Solidity registry for device authorization, contiguous observation sequencing, key rotation, and commitment events.
- `vertices-sim` and `vertices-verify`: a deterministic reference device and an independent verification CLI.

This is a reference implementation and development SDK for the Vertices security and safety layer. The simulator uses a fixed test key and must never be deployed or funded as a real device.

## Development environment

This project uses a Nix flake to provide Rust, Solidity, and supporting tools reproducibly. Contract work uses Base's Foundry build (`base-forge`, `base-cast`, `base-anvil`) so Base precompiles behave locally as they do on-chain.

```sh
nix develop
just check
```

The host requires Nix with flakes enabled. The flake pins and installs Base Foundry (`base-forge`, `base-cast`, and `base-anvil`) alongside Rust and Solidity, so no machine-level Foundry installation is required. On macOS, install Nix using your organization’s approved installer, then restart the terminal before running the commands above.

`just check` also starts a disposable local Base node, deploys a fresh registry to it, and runs the full device lifecycle: registration, state reads, observation commitment, both key rotations, and revocation. This gives CI a real deploy-and-interact check without spending testnet funds.

## Check the Merkle primitives

The `vertices_core::merkle` module computes SHA-384 roots and verifies inclusion for batches of 1–256 raw leaves. The accumulator occupies 434 bytes, excluding hash scratch space. A proof carries at most eight sibling hashes (384 bytes). Keep the original leaves to generate proofs and authenticate the count alongside the root.

Run the host tests and bare-metal checks independently of Base inside `nix develop`. The shell includes the `thumbv8m.main-none-eabi` target.

```sh
cargo test -p vertices-core -p vertices-spool
cargo test -p vertices-crypto-host --features software
just hybrid-interop
just core-check
```

## Run the reference flow

```sh
nix develop
cargo run -p vertices-sim
```

The command prints a signed envelope, its commitment hash, and the values needed for on-chain anchoring. See [the Base Sepolia execution guide](docs/base-sepolia.md) for deployment and independent verification, and [the observation publication and verification flow](docs/observation-flow.md) for the high-level architecture.
