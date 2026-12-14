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

# Check the allocation-free core on the host and bare-metal Arm.
core-check:
    cargo check -p vertices-core --no-default-features
    cargo check -p vertices-core -p vertices-crypto --no-default-features --target thumbv8m.main-none-eabi

# Use the compiler supplied by the development shell, without network lookups.
contract-test:
    base-forge test --root contracts --offline --use "$(command -v solc)"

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

# Execute all repository checks.
check: rust-check core-check hybrid-interop contract-test contract-smoke
