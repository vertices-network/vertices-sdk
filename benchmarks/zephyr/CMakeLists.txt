cmake_minimum_required(VERSION 3.20)
find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(vertices_benchmark C)
target_sources(app PRIVATE src/main.c)

get_filename_component(sdk "${CMAKE_CURRENT_LIST_DIR}/../.." ABSOLUTE)
include("${sdk}/crates/zephyr-target.cmake")
set(cargo_dir "${CMAKE_BINARY_DIR}/cargo")
set(archive "${cargo_dir}/${VERTICES_RUST_TARGET}/release/libvertices_bench_ffi.a")
string(REPLACE "-" "_" cc_target "${VERTICES_RUST_TARGET}")
# Cargo tracks the Rust, C, fixture and feature dependencies itself.
add_custom_target(bench_archive
    COMMAND ${CMAKE_COMMAND} -E env "CARGO_TARGET_DIR=${cargo_dir}"
        "CC_${cc_target}=${CMAKE_C_COMPILER}" "AR_${cc_target}=${CMAKE_AR}"
        cargo build --locked --release --target "${VERTICES_RUST_TARGET}"
        -p vertices-bench-ffi --features compare
    WORKING_DIRECTORY "${sdk}"
    BYPRODUCTS "${archive}"
    VERBATIM)
add_library(bench_rust STATIC IMPORTED GLOBAL)
set_target_properties(bench_rust PROPERTIES IMPORTED_LOCATION "${archive}")
add_dependencies(bench_rust bench_archive)
target_link_libraries(app PRIVATE bench_rust)
