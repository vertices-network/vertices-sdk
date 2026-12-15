#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z "${VERTICES_MLDSA_SRC:-}" ]]; then
    VERTICES_MLDSA_SRC="$(scripts/mldsa-source.sh)"
    export VERTICES_MLDSA_SRC
fi
out="${CARGO_TARGET_DIR:-target}"
args=(--locked --release -p vertices-bench)
if [[ $# -eq 0 ]]; then set -- posix; fi
case "$1" in
    source) printf '%s\n' "$VERTICES_MLDSA_SRC" ;;
    host)
        cargo test "${args[@]}" --features embassy --lib -- --nocapture
        cargo run "${args[@]}" --features portable --bin bench-host
        ;;
    posix|embassy)
        if [[ "$1" == embassy ]]; then
            runner=(--features embassy --bin bench-embassy)
        else
            runner=(--features compare --bin bench-posix)
        fi
        cargo run "${args[@]}" "${runner[@]}" |
            python3 scripts/bench-report.py --file - --out "$out/bench-$1/capture.csv"
        ;;
    zephyr)
        : "${ZEPHYR_BASE:?Activate a Zephyr environment with ZEPHYR_BASE set}"
        build="$out/bench-zephyr"
        cmake -GNinja -S benchmarks/zephyr -B "$build" -DBOARD=qemu_riscv32 "${@:2}"
        cmake --build "$build"
        python3 benchmarks/zephyr/qemu.py "$build/zephyr/zephyr.elf" |
            python3 scripts/bench-report.py --file - --out "$build/capture.csv"
        ;;
    m33)
        cargo build "${args[@]}" --lib --features embassy --target thumbv8m.main-none-eabi
        cargo build --locked --release -p vertices-bench-ffi --target thumbv8m.main-none-eabi
        ;;
    rv32|rv32-compare)
        export CC_riscv32imac_unknown_none_elf="${CC_riscv32imac_unknown_none_elf:-riscv64-unknown-elf-gcc}"
        export AR_riscv32imac_unknown_none_elf="${AR_riscv32imac_unknown_none_elf:-${CC_riscv32imac_unknown_none_elf%gcc}ar}"
        target=riscv32imac-unknown-none-elf
        build="$out/bench-$1"
        rvflags=(-Os -march=rv32imac_zicsr_zifencei -mabi=ilp32 -nostartfiles)
        features=(--no-default-features)
        if [[ "$1" == rv32-compare ]]; then
            features+=(--features compare)
            rvflags+=(-DBENCH_COMPARE -Wl,--defsym=compare=1)
        fi
        cargo build --locked --release -p vertices-bench-ffi --target "$target" \
            --target-dir "$build" "${features[@]}"
        "$CC_riscv32imac_unknown_none_elf" "${rvflags[@]}" \
            -Wl,--gc-sections,--no-relax -T benchmarks/rv32/virt.ld benchmarks/rv32/virt.c \
            "$build/$target/release/libvertices_bench_ffi.a" -o "$build/virt.elf"
        python3 - "$build/virt.elf" <<'PYTHON'
import subprocess, sys
subprocess.run(["qemu-system-riscv32", "-M", "virt", "-bios", "none", "-nographic",
                "-monitor", "none", "-kernel", sys.argv[1]], check=True, timeout=90)
PYTHON
        ;;
    *) echo "usage: $0 [posix|embassy|zephyr|host|rv32|rv32-compare|m33|source]" >&2; exit 2 ;;
esac
