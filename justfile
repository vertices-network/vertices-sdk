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

# Inject power cuts into NOR writes and checkpoint transitions.
recovery-test:
    cargo test --locked -p vertices-spool
    cargo test --locked -p vertices-spool --no-default-features
    cargo check --locked -p vertices-spool --no-default-features --target riscv32imac-unknown-none-elf
    cargo check --locked -p vertices-spool --no-default-features --target thumbv8m.main-none-eabi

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

# Verify evidence independently and report storage and disclosure sizes.
bench-host:
    python3 -B tests/bench_capture.py
    scripts/bench-embedded.sh host

# Compare both RAM modes using the host monotonic clock.
bench-posix:
    scripts/bench-embedded.sh posix

# Run the Rust async workload with the Embassy host executor and clock.
bench-embassy:
    scripts/bench-embedded.sh embassy

# Build and run the Zephyr application on qemu_riscv32.
bench-zephyr:
    scripts/bench-embedded.sh zephyr

# Run both configurations with the same public signing inputs in QEMU.
bench-rv32-compare:
    scripts/bench-embedded.sh rv32-compare

# Run the portable RV32 library under QEMU with a painted stack.
bench-rv32:
    scripts/bench-embedded.sh rv32

# Cross-compile the static library with a Cortex-M33 toolchain.
bench-m33:
    scripts/bench-embedded.sh m33

# Execute all repository checks.
check: rust-check core-check recovery-test live-test hybrid-interop batch-test portable-test bench-host bench-posix bench-embassy contract-test anchor-test contract-smoke

# Generate the public library reference including optional signing and C batch APIs.
docs-api:
    scripts/mldsa-source.sh > /dev/null
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --lib --no-deps --features vertices-crypto-host/software,vertices-c-ffi/hybrid-reduced

# Build a standalone Pages artifact, including the browser SDK and agent exports.
docs-build: docs-api
    cargo build --locked --release --target wasm32-unknown-unknown -p vertices-crypto --features software --example playground
    python3 -B docs/site/build.py

# Check the public guides, agent links, protocol vectors and browser implementation.
docs-check: docs-build
    cargo test --locked --doc --workspace --features vertices-crypto-host/software,vertices-c-ffi/hybrid-reduced
    cargo test --locked -p vertices-core
    python3 -B docs/site/check.py
    node --check target/site/assets/site.js
    node docs/site/check-tools.mjs

# Serve the built site locally. Re-run just docs-build after edits.
docs: docs-build
    python3 -m http.server 4321 --bind 127.0.0.1 --directory target/site

# Build the private ESP32-C6-Pico image with local Wi-Fi credentials.
c6-build wifi_file=".env":
    scripts/build-c6.sh {{quote(wifi_file)}}

# Flash the standalone node without running a dashboard.
c6-flash port wifi_file=".env": (c6-build wifi_file)
    python3 -B demos/live/c6.py --flash --port {{quote(port)}}

# Flash, then find the node over Wi-Fi and open the local viewer.
c6-live port wifi_file=".env": (c6-flash port wifi_file) c6-attach

# Locate a Pico on the LAN or specify its IPv4 address. No USB required.
c6-attach address="auto":
    CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}/c6" cargo build --locked --manifest-path platforms/zenoh/Cargo.toml --bin vertices-live-zenoh
    python3 -B demos/live/c6.py --address {{quote(address)}}

# Watch UART0 or native USB logs at 115200 baud. Exit with Ctrl+C.
c6-logs port:
    python3 -B demos/live/c6.py --logs --port {{quote(port)}}

# Test board messages, portable signing and clock sync without a board.
c6-test:
    VERTICES_MLDSA_SRC="${VERTICES_MLDSA_SRC:-$(scripts/mldsa-source.sh)}" cargo test --locked --manifest-path platforms/embassy/esp32-c6-pico/Cargo.toml --lib
    python3 -B demos/live/test_c6.py

# Run the local POSIX node and browser dashboard.
live:
    cargo build --release --locked -p vertices-live-node
    python3 -B demos/live/serve.py "${CARGO_TARGET_DIR:-target}/release/vertices-live-node"

# Connect the local viewer to a single Zenoh publisher using its pinned enrollment.
live-zenoh address pin:
    cargo build --locked --manifest-path platforms/zenoh/Cargo.toml --bin vertices-live-zenoh
    python3 -B demos/live/serve.py "${CARGO_TARGET_DIR:-platforms/zenoh/target}/debug/vertices-live-zenoh" --port 8766 --zenoh {{quote(address)}} {{quote(pin)}}

# Run a loopback-only publisher with public test keys.
live-publisher:
    cargo run --locked --manifest-path platforms/zenoh/Cargo.toml --example publisher

# Verify the direct link, signatures, loss of heartbeat and reconnect.
live-zenoh-test:
    cargo test --locked --manifest-path platforms/zenoh/Cargo.toml
    cargo build --locked --manifest-path platforms/zenoh/Cargo.toml --bins --examples
    python3 -B demos/live/test_zenoh.py "${CARGO_TARGET_DIR:-platforms/zenoh/target}/debug"

# Kill and restore the actual demo process during collection and before ACK.
live-test:
    cargo build --release --locked -p vertices-live-node
    python3 -B demos/live/test_recovery.py "${CARGO_TARGET_DIR:-target}/release/vertices-live-node"
