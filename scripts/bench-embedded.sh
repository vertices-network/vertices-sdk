#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
host="$(rustc -vV | sed -n 's/^host: //p')"
manifest="$(cargo metadata --locked --format-version 1 --filter-platform "$host" |
    jq -er '.packages[] | select(.name == "aws-lc-sys") | .manifest_path')"
export VERTICES_MLDSA_SRC="$(dirname "$manifest")/aws-lc/crypto/fipsmodule/ml_dsa/mldsa"
test -f "$VERTICES_MLDSA_SRC/mldsa_native_bcm.c" || { echo "Missing portable mldsa-native source" >&2; exit 1; }
args=(--locked --release -p vertices-bench --features portable)
case "${1:-host}" in
    source) printf '%s\n' "$VERTICES_MLDSA_SRC" ;;
    m33) cargo build "${args[@]}" --lib --target thumbv8m.main-none-eabi ;;
    host)
        cargo test "${args[@]}" --features compare --lib -- --nocapture
        cargo run "${args[@]}" --bin bench-host
        ;;
    ram|flash|rv32|compare|rv32-compare)
        compare=OFF
        rvflags=(-Os -march=rv32imac_zicsr_zifencei -mabi=ilp32 -nostartfiles)
        if [[ "$1" == *compare ]]; then
            compare=ON
            args+=(--features compare)
            rvflags+=(-DBENCH_COMPARE -Wl,--defsym=compare=1)
            export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}/bench-compare"
        fi
        target=riscv32imac-unknown-none-elf
        cargo build "${args[@]}" --lib --target "$target"
        export BENCH_LIB="$(cd "${CARGO_TARGET_DIR:-target}/$target/release" && pwd)/libvertices_bench.a"
        build="$PWD/target/bench-c6-$1"
        if [[ "$1" == rv32* ]]; then
            mkdir -p "$build"
            riscv32-esp-elf-gcc "${rvflags[@]}" \
                -Wl,--gc-sections,--no-relax -T benchmarks/rv32/virt.ld \
                benchmarks/rv32/virt.c "$BENCH_LIB" -o "$build/virt.elf"
            python3 - "$build/virt.elf" <<'PYTHON'
import subprocess, sys
subprocess.run(["qemu-system-riscv32", "-M", "virt", "-bios", "none", "-nographic",
                "-monitor", "none", "-kernel", sys.argv[1]], check=True, timeout=90)
PYTHON
            exit 0
        fi
        defaults="$PWD/benchmarks/esp32c6/sdkconfig.defaults"
        if [[ "$1" != flash ]]; then defaults+=";$PWD/benchmarks/esp32c6/sdkconfig.ram"; fi
        if [[ "$compare" == ON ]]; then defaults+=";$PWD/benchmarks/esp32c6/sdkconfig.compare"; fi
        cd benchmarks/esp32c6
        IDF_TARGET=esp32c6 IDF_COMPONENT_MANAGER=0 idf.py -B "$build" \
            -D BENCH_COMPARE="$compare" -D SDKCONFIG="$build/sdkconfig" -D SDKCONFIG_DEFAULTS="$defaults" build
        riscv32-esp-elf-size "$build/vertices_bench.elf"
        ;;
    *) echo "usage: $0 [host|ram|compare|flash|rv32|rv32-compare|m33]" >&2; exit 2 ;;
esac
