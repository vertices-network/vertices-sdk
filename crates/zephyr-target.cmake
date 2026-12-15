# Include after find_package(Zephyr) so the board's Kconfig is available.
# Applications can always select a different compatible Rust target explicitly.
if(NOT VERTICES_RUST_TARGET)
    if(CONFIG_RISCV AND NOT CONFIG_64BIT AND CONFIG_RISCV_ISA_EXT_M
       AND CONFIG_RISCV_ISA_EXT_A AND CONFIG_RISCV_ISA_EXT_C)
        set(VERTICES_RUST_TARGET riscv32imac-unknown-none-elf)
    elseif(CONFIG_CPU_CORTEX_M33 AND NOT CONFIG_FP_HARDABI)
        set(VERTICES_RUST_TARGET thumbv8m.main-none-eabi)
    else()
        message(FATAL_ERROR "Pass -DVERTICES_RUST_TARGET matching the board's ISA and ABI")
    endif()
endif()
