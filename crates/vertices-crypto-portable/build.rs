use std::{env, process::Command};

fn source_dir() -> String {
    if let Ok(path) = env::var("VERTICES_MLDSA_SRC") {
        return path;
    }
    let source = Command::new("../../scripts/mldsa-source.sh")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .expect("locate the pinned mldsa-native source");
    assert!(
        source.status.success(),
        "Run scripts/mldsa-source.sh with jq installed to cache the locked sources, \
         or set VERTICES_MLDSA_SRC. {}",
        String::from_utf8_lossy(&source.stderr)
    );
    String::from_utf8(source.stdout).unwrap().trim().to_owned()
}

fn main() {
    println!("cargo:rerun-if-env-changed=VERTICES_MLDSA_SRC");
    println!("cargo:rerun-if-changed=../../Cargo.lock");
    println!("cargo:rerun-if-changed=../../scripts/mldsa-source.sh");
    println!("cargo:rerun-if-changed=native");
    let src = source_dir();
    println!("cargo:rerun-if-changed={src}");
    let mut build = cc::Build::new();
    build.include("native").include(src).opt_level_str("s");
    let target = env::var("TARGET").unwrap();
    if target == "riscv32imac-unknown-none-elf" {
        build
            .compiler("riscv32-esp-elf-gcc")
            .archiver("riscv32-esp-elf-ar")
            .flag("-fstack-usage")
            .flag("-march=rv32imac")
            .flag("-mabi=ilp32");
    }
    if target == "thumbv8m.main-none-eabi" {
        build.flag("-mcpu=cortex-m33").flag("-ffreestanding");
    }
    if cfg!(feature = "reduced-ram") || !cfg!(feature = "full-ram") {
        build.file("native/portable.c");
    }
    if cfg!(feature = "full-ram") {
        build.file("native/full.c");
    }
    build.compile("vertices_portable");
}
