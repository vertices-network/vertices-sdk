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
    // Let cc-rs resolve the target-specific CC and AR from the caller.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("none") {
        build
            .flag("-ffreestanding")
            .flag_if_supported("-fstack-usage");
    }
    if cfg!(feature = "reduced-ram") || !cfg!(feature = "full-ram") {
        build.file("native/portable.c");
    }
    if cfg!(feature = "full-ram") {
        build.file("native/full.c");
    }
    build.compile("vertices_portable");
}
