set working-directory := '..'

# Run the local POSIX node and browser dashboard.
[default]
serve:
    cargo build --release --locked -p vertices-live-node
    python3 -B demos/live/serve.py "${CARGO_TARGET_DIR:-target}/release/vertices-live-node"

# Run a loopback-only publisher with public test keys.
publisher:
    cargo run --locked --manifest-path platforms/zenoh/Cargo.toml --example publisher

# Connect the local viewer to a single Zenoh publisher using its pinned enrollment.
zenoh address pin:
    cargo build --locked --manifest-path platforms/zenoh/Cargo.toml --bin vertices-live-zenoh
    python3 -B demos/live/serve.py "${CARGO_TARGET_DIR:-platforms/zenoh/target}/debug/vertices-live-zenoh" --port 8766 --zenoh {{quote(address)}} {{quote(pin)}}
