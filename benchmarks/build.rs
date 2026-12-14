fn main() {
    #[cfg(feature = "portable")]
    {
        println!("cargo:rerun-if-env-changed=VERTICES_MLDSA_SRC");
        println!("cargo:rerun-if-changed=native");
        let src = std::env::var("VERTICES_MLDSA_SRC").unwrap_or_else(|_| {
            let path = std::process::Command::new("../scripts/bench-embedded.sh")
                .arg("source")
                .env("CARGO_NET_OFFLINE", "true")
                .output()
                .expect("locate the pinned mldsa-native source");
            assert!(
                path.status.success(),
                "use scripts/bench-embedded.sh with jq installed"
            );
            String::from_utf8(path.stdout).unwrap().trim().to_owned()
        });
        println!("cargo:rerun-if-changed={src}");
        let mut build = cc::Build::new();
        build
            .include("native")
            .include(src)
            .file("native/portable.c")
            .opt_level_str("s");
        if std::env::var("TARGET").unwrap() == "riscv32imac-unknown-none-elf" {
            build
                .compiler("riscv32-esp-elf-gcc")
                .archiver("riscv32-esp-elf-ar")
                .flag("-fstack-usage")
                .flag("-march=rv32imac")
                .flag("-mabi=ilp32");
        }
        if std::env::var("TARGET").unwrap() == "thumbv8m.main-none-eabi" {
            build.flag("-mcpu=cortex-m33").flag("-ffreestanding");
        }
        #[cfg(feature = "compare")]
        build.file("native/full.c");
        build.compile("vertices_portable");
    }
}
