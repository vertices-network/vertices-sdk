set working-directory := '..'

[private]
@default:
    {{quote(just_executable())}} --list board c6

# Build the private ESP32-C6-Pico image with local Wi-Fi credentials.
build wifi_file=".env":
    scripts/build-c6.sh {{quote(wifi_file)}}

# Flash the standalone node without running a dashboard.
flash port wifi_file=".env": (build wifi_file)
    python3 -B demos/live/c6.py --flash --port {{quote(port)}}

# Flash, then find the node over Wi-Fi and open the local viewer.
live port wifi_file=".env": (flash port wifi_file) attach

# Locate a Pico on the LAN or specify its IPv4 address. No USB required.
attach address="auto":
    CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}/c6" cargo build --locked --manifest-path platforms/zenoh/Cargo.toml --bin vertices-live-zenoh
    python3 -B demos/live/c6.py --address {{quote(address)}}

# Watch UART0 or native USB logs at 115200 baud. Exit with Ctrl+C.
logs port:
    python3 -B demos/live/c6.py --logs --port {{quote(port)}}

# Flash the USB-only fixture, drop an ACK and reset both endpoints.
delivery port:
    scripts/build-c6.sh --usb-delivery
    cargo build --locked --release -p vertices-live-node
    python3 -B demos/live/c6_delivery.py "${CARGO_TARGET_DIR:-target}/release/vertices-live-node" --port {{quote(port)}}

# Replace the firmware and partition table, then test onboard NOR across reset or physical power loss.
[arg("mode", pattern="reset|power")]
nor port mode="reset":
    scripts/build-c6.sh --nor-delivery
    cargo build --locked --release -p vertices-live-node
    python3 -B demos/live/c6_delivery.py "${CARGO_TARGET_DIR:-target}/release/vertices-live-node" --port {{quote(port)}} --nor {{quote(mode)}}

# Test board messages, portable signing and clock sync without a board.
test:
    VERTICES_MLDSA_SRC="${VERTICES_MLDSA_SRC:-$(scripts/mldsa-source.sh)}" cargo test --locked --manifest-path platforms/embassy/esp32-c6-pico/Cargo.toml --lib --features nor-delivery
    python3 -B demos/live/test_c6.py
    cargo build --locked --release -p vertices-live-node
    VERTICES_MLDSA_SRC="${VERTICES_MLDSA_SRC:-$(scripts/mldsa-source.sh)}" cargo build --locked --manifest-path platforms/embassy/esp32-c6-pico/Cargo.toml --bin c6-delivery --no-default-features --features usb-delivery
    python3 -B demos/live/c6_delivery.py "${CARGO_TARGET_DIR:-target}/release/vertices-live-node" --native "${CARGO_TARGET_DIR:-platforms/embassy/esp32-c6-pico/target}/debug/c6-delivery"
