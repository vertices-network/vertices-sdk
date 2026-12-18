#!/usr/bin/env bash
# Keep the C compiler, target and output directory local to this board build.
set -euo pipefail
cd "$(dirname "$0")/.."
board=platforms/embassy/esp32-c6-pico
target=riscv32imac-unknown-none-elf
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}/c6"
umask 077
mkdir -p "$CARGO_TARGET_DIR"
chmod 700 "$CARGO_TARGET_DIR"
binary=vertices-c6
options=()
if [[ ${1:-} == --usb-delivery || ${1:-} == --nor-delivery ]]; then
    binary=c6-delivery
    options=(--no-default-features --features "${1#--}")
fi
wifi_file=${1:-.env}
if [[ "$wifi_file" == .env && ! -f .env ]]; then
    wifi_file="$board/.env"
fi
if [[ "$wifi_file" != /* ]]; then wifi_file="$PWD/$wifi_file"; fi
export C6_WIFI_FILE="$wifi_file"
if [[ -z "${CC_riscv32imac_unknown_none_elf:-}" ]]; then
    compiler=$(command -v riscv32-esp-elf-gcc || true)
    if [[ -z "$compiler" ]]; then
        for candidate in "${IDF_TOOLS_PATH:-$HOME/.espressif}"/tools/riscv32-esp-elf/*/*/bin/riscv32-esp-elf-gcc; do
            if [[ -x "$candidate" ]]; then compiler=$candidate; fi
        done
    fi
    if [[ -z "$compiler" ]]; then
        echo "Install the ESP-IDF RISC-V GCC tools or set CC_riscv32imac_unknown_none_elf and AR_riscv32imac_unknown_none_elf." >&2
        exit 1
    fi
    export CC_riscv32imac_unknown_none_elf="$compiler"
    export AR_riscv32imac_unknown_none_elf="${compiler%gcc}ar"
fi
export CFLAGS_riscv32imac_unknown_none_elf="${CFLAGS_riscv32imac_unknown_none_elf:-} -march=rv32imac -mabi=ilp32"
export VERTICES_MLDSA_SRC="${VERTICES_MLDSA_SRC:-$(scripts/mldsa-source.sh)}"
cargo build --manifest-path "$board/Cargo.toml" --locked --release --target "$target" --bin "$binary" "${options[@]}"
elf="$CARGO_TARGET_DIR/$target/release/$binary"
espflash save-image --skip-update-check --chip esp32c6 --flash-size 4mb "$elf" "$elf.bin"
chmod 600 "$elf.bin"
