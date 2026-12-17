include_guard(GLOBAL)

# Import this directory with `add_subdirectory()` from a CMake application, then
# link its C-facing protocol adapter as `vertices::c_ffi`.
if(DEFINED ZEPHYR_BASE)
    include("${CMAKE_CURRENT_LIST_DIR}/zephyr-target.cmake")
endif()
if(NOT DEFINED VERTICES_RUST_TARGET OR VERTICES_RUST_TARGET STREQUAL "")
    message(FATAL_ERROR
        "VERTICES_RUST_TARGET is required; set it before adding vertices-sdk/crates")
endif()

set(VERTICES_RUST_TARGET_DIR "${CMAKE_BINARY_DIR}/rust-target" CACHE PATH
    "Cargo target directory used by the surrounding CMake build")

set(VERTICES_SDK_DIR "${CMAKE_CURRENT_LIST_DIR}/..")
# Existing singleton-only consumers need no C crypto toolchain.
set(vertices_ffi_features)
set(vertices_c_env)
set(vertices_ffi_dir "${VERTICES_RUST_TARGET_DIR}")
if(VERTICES_BATCH_RAM)
    if(NOT VERTICES_BATCH_RAM MATCHES "^(reduced|full)$")
        message(FATAL_ERROR "VERTICES_BATCH_RAM must be reduced or full")
    endif()
    # Use the application's cross toolchain for the portable C arithmetic.
    string(REPLACE "-" "_" vertices_cc_target "${VERTICES_RUST_TARGET}")
    list(APPEND vertices_c_env "CC_${vertices_cc_target}=${CMAKE_C_COMPILER}"
                             "AR_${vertices_cc_target}=${CMAKE_AR}")
    list(APPEND vertices_ffi_features --features "hybrid-${VERTICES_BATCH_RAM}")
    # Separate outputs prevent reusing the wrong archive after menuconfig changes.
    set(vertices_ffi_dir "${VERTICES_RUST_TARGET_DIR}/${VERTICES_BATCH_RAM}")
endif()
if(VERTICES_JOURNAL)
    list(APPEND vertices_ffi_features --features journal)
    set(vertices_ffi_dir "${vertices_ffi_dir}/journal")
endif()
set(VERTICES_C_FFI_ARCHIVE
    "${vertices_ffi_dir}/${VERTICES_RUST_TARGET}/release/libvertices_c_ffi.a")

file(GLOB_RECURSE VERTICES_RUST_SOURCES
    "${CMAKE_CURRENT_LIST_DIR}/vertices-core/src/*.rs"
    "${CMAKE_CURRENT_LIST_DIR}/vertices-storage/src/*.rs"
    "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto/src/*.rs"
    "${CMAKE_CURRENT_LIST_DIR}/vertices-c-ffi/src/*.rs"
    "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto-portable/src/*.rs"
    "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto-portable/native/*")

add_custom_command(
    OUTPUT "${VERTICES_C_FFI_ARCHIVE}"
    COMMAND ${CMAKE_COMMAND} -E env "CARGO_TARGET_DIR=${vertices_ffi_dir}" ${vertices_c_env}
        cargo build --locked --release --target ${VERTICES_RUST_TARGET}
        --package vertices-c-ffi ${vertices_ffi_features}
    WORKING_DIRECTORY "${VERTICES_SDK_DIR}"
    DEPENDS ${VERTICES_RUST_SOURCES}
            "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto-portable/Cargo.toml"
            "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto-portable/build.rs"
            "${VERTICES_SDK_DIR}/scripts/mldsa-source.sh"
            "${VERTICES_SDK_DIR}/Cargo.toml"
            "${VERTICES_SDK_DIR}/Cargo.lock"
            "${CMAKE_CURRENT_LIST_DIR}/vertices-core/Cargo.toml"
            "${CMAKE_CURRENT_LIST_DIR}/vertices-storage/Cargo.toml"
            "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto/Cargo.toml"
            "${CMAKE_CURRENT_LIST_DIR}/vertices-c-ffi/Cargo.toml"
    VERBATIM
    COMMENT "Building Vertices Rust C ABI library for ${VERTICES_RUST_TARGET}")

add_custom_target(vertices_c_ffi_archive DEPENDS "${VERTICES_C_FFI_ARCHIVE}")
add_library(vertices_c_ffi STATIC IMPORTED GLOBAL)
set_target_properties(vertices_c_ffi PROPERTIES
    IMPORTED_LOCATION "${VERTICES_C_FFI_ARCHIVE}"
    INTERFACE_INCLUDE_DIRECTORIES "${CMAKE_CURRENT_LIST_DIR}/vertices-c-ffi/include")
add_dependencies(vertices_c_ffi vertices_c_ffi_archive)
add_library(vertices::c_ffi ALIAS vertices_c_ffi)

# Platform-neutral adapters for TEE, secure-element, PSA, and HSM providers.
set(VERTICES_CRYPTO_PLATFORM_ARCHIVE
    "${VERTICES_RUST_TARGET_DIR}/${VERTICES_RUST_TARGET}/release/libvertices_crypto_platform.a")
file(GLOB_RECURSE VERTICES_CRYPTO_PLATFORM_RUST_SOURCES
    "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto-platform/src/*.rs")
add_custom_command(
    OUTPUT "${VERTICES_CRYPTO_PLATFORM_ARCHIVE}"
    COMMAND ${CMAKE_COMMAND} -E env "CARGO_TARGET_DIR=${VERTICES_RUST_TARGET_DIR}"
        cargo build --locked --release --target ${VERTICES_RUST_TARGET}
        --package vertices-crypto-platform
    WORKING_DIRECTORY "${VERTICES_SDK_DIR}"
    DEPENDS ${VERTICES_CRYPTO_PLATFORM_RUST_SOURCES}
            "${VERTICES_SDK_DIR}/Cargo.toml"
            "${VERTICES_SDK_DIR}/Cargo.lock"
            "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto/Cargo.toml"
            "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto-platform/Cargo.toml"
    COMMENT "Building Vertices crypto platform adapters for ${VERTICES_RUST_TARGET}")

add_custom_target(vertices_crypto_platform_archive DEPENDS "${VERTICES_CRYPTO_PLATFORM_ARCHIVE}")
add_library(vertices_crypto_platform STATIC IMPORTED GLOBAL)
set_target_properties(vertices_crypto_platform PROPERTIES
    IMPORTED_LOCATION "${VERTICES_CRYPTO_PLATFORM_ARCHIVE}"
    INTERFACE_INCLUDE_DIRECTORIES "${CMAKE_CURRENT_LIST_DIR}/vertices-crypto-platform/include")
add_dependencies(vertices_crypto_platform vertices_crypto_platform_archive)
add_library(vertices::crypto_platform ALIAS vertices_crypto_platform)
