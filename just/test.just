set working-directory := '..'

[private]
@default:
    {{quote(just_executable())}} --list test

# Format and test the Rust workspace.
rust:
    cargo fmt --all -- --check
    cargo test --workspace --features vertices-crypto-host/software

# Check the allocation-free core on the host and bare-metal Arm.
core:
    cargo check -p vertices-core --no-default-features
    cargo check -p vertices-core -p vertices-crypto --no-default-features --target thumbv8m.main-none-eabi

# Independently verify both signatures with OpenSSL 3.5 or later.
crypto:
    cargo test -p vertices-crypto-host --features software --test hybrid openssl_checks -- --ignored

# Test each single-mode firmware configuration and runtime switching.
portable:
    cargo test --locked -p vertices-crypto-portable
    cargo test --locked -p vertices-crypto-portable --no-default-features --features full-ram
    cargo test --locked -p vertices-crypto-portable --all-features
    cargo test --locked -p vertices-c-ffi --features hybrid-reduced,journal
    cargo test --locked -p vertices-c-ffi --features hybrid-full

# Independently reconstruct the demo proof and exercise both CLIs.
batch:
    cargo build --locked -p vertices-sim -p vertices-verify
    python3 -B tests/batch_demo.py "${CARGO_TARGET_DIR:-target}/debug"

# Test RAM, custom storage, NOR power cuts and the C journal.
recovery:
    cargo test --locked -p vertices-storage
    cargo build --locked -p vertices-c-ffi --features journal
    cc -std=c11 -Icrates/vertices-c-ffi/include tests/journal.c "${CARGO_TARGET_DIR:-target}/debug/libvertices_c_ffi.a" -lm -ldl -lpthread -o "${CARGO_TARGET_DIR:-target}/debug/journal-test"
    "${CARGO_TARGET_DIR:-target}/debug/journal-test"
    cargo build --release --locked -p vertices-c-ffi --features journal --target thumbv8m.main-none-eabi
    cargo build --release --locked -p vertices-c-ffi --features journal --target riscv32imac-unknown-none-elf
    cargo test --locked -p vertices-storage --no-default-features
    cargo check --locked -p vertices-storage --no-default-features --target riscv32imac-unknown-none-elf
    cargo check --locked -p vertices-storage --no-default-features --target thumbv8m.main-none-eabi

# Kill and restore the actual demo process during collection and before ACK.
live:
    cargo build --release --locked -p vertices-live-node
    python3 -B demos/live/test_recovery.py "${CARGO_TARGET_DIR:-target}/release/vertices-live-node"

# Verify the direct link, signatures, loss of heartbeat and reconnect.
zenoh:
    cargo test --locked --manifest-path platforms/zenoh/Cargo.toml
    cargo build --locked --manifest-path platforms/zenoh/Cargo.toml --bins --examples
    python3 -B demos/live/test_zenoh.py "${CARGO_TARGET_DIR:-platforms/zenoh/target}/debug"
