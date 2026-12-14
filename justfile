set dotenv-load := true

# Enter the reproducible development environment.
shell:
    nix develop

# Format and test the Rust workspace.
rust-check:
    cargo fmt --all -- --check
    cargo test --workspace --features vertices-crypto-host/software

# Independently verify both signatures with OpenSSL 3.5 or later.
hybrid-interop:
    cargo test -p vertices-crypto-host --features software --test hybrid openssl_checks -- --ignored

# Disclose only the third of five readings and verify it locally.
batch-demo:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p target
    out="$(mktemp -d target/batch.XXXXXX)/reading-3"
    cargo run --quiet --locked -p vertices-sim -- batch --count 5 --index 2 --out "$out"
    cargo run --quiet --locked -p vertices-verify -- batch --proof "$out/proof.cbor" --trust tests/fixtures/device.cbor --payload "$out/payload.bin" --metadata-uri-file "$out/uri.bin"

# Independently reconstruct the demo proof and exercise both CLIs.
batch-test:
    cargo build --locked -p vertices-sim -p vertices-verify
    python3 -B tests/batch_demo.py "${CARGO_TARGET_DIR:-target}/debug"

# Check the allocation-free core on the host and bare-metal Arm.
core-check:
    cargo check -p vertices-core --no-default-features
    cargo check -p vertices-core -p vertices-crypto -p vertices-base --no-default-features --target thumbv8m.main-none-eabi

# Use the compiler supplied by the development shell, without network lookups.
contract-test:
    base-forge test --root contracts --offline --use "$(command -v solc)"

# Pass Rust-generated calldata through the local Base EVM and check the emitted event.
anchor-test:
    cargo build --locked -p vertices-sim -p vertices-verify
    python3 -B tests/batch_anchor.py "${CARGO_TARGET_DIR:-target}/debug"

# Deploy and exercise every public registry call against a local Base-compatible node.
contract-smoke:
    scripts/smoke-test-base-anvil.sh

# End-to-end contract integration test (the smoke-test name is retained for compatibility).
contract-integration:
    scripts/smoke-test-base-anvil.sh

# Print integration-test actions, transaction hashes, and state reads.
contract-integration-verbose:
    INTEGRATION_VERBOSE=1 scripts/smoke-test-base-anvil.sh

# Run the same lifecycle on Base Sepolia. Deploys a new contract and spends test ETH.
contract-integration-base-sepolia:
    scripts/smoke-test-base-anvil.sh --base-sepolia

# Deploy to Base Sepolia. Requires BASE_SEPOLIA_RPC_URL and DEPLOYER_PRIVATE_KEY.
deploy-base-sepolia:
    scripts/deploy-base-sepolia.sh

# Test each single-mode firmware configuration and runtime switching.
portable-test:
    cargo test --locked -p vertices-crypto-portable
    cargo test --locked -p vertices-crypto-portable --no-default-features --features full-ram
    cargo test --locked -p vertices-crypto-portable --all-features
    cargo test --locked -p vertices-c-ffi --features hybrid-reduced
    cargo test --locked -p vertices-c-ffi --features hybrid-full

# Exercise the portable ML-DSA implementation and report on-disk and wire sizes.
bench-host:
    python3 -B tests/c6_capture.py
    scripts/bench-embedded.sh host

# Build the ESP32-C6 RAM application in an activated ESP-IDF environment.
bench-c6:
    scripts/bench-embedded.sh ram

# Build a RAM-only paired comparison of both ML-DSA memory configurations.
bench-c6-compare:
    scripts/bench-embedded.sh compare

# Run both configurations with the same public signing inputs in QEMU.
bench-rv32-compare:
    scripts/bench-embedded.sh rv32-compare

# Build the normal application image for sizing only. Never writes to the board.
bench-c6-size:
    scripts/bench-embedded.sh flash

# Run the portable RV32 library under QEMU with a painted stack.
bench-rv32:
    scripts/bench-embedded.sh rv32

# Cross-compile the static library with a Cortex-M33 toolchain.
bench-m33:
    scripts/bench-embedded.sh m33

# Execute all repository checks.
check: rust-check core-check hybrid-interop batch-test portable-test bench-host contract-test anchor-test contract-smoke
