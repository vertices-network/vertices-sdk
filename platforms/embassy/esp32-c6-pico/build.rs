use std::{env, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return;
    }
    println!("cargo:rustc-link-arg=-Tlinkall.x");
    if env::var_os("CARGO_FEATURE_WIFI").is_none() {
        return;
    }
    const HELPER: &str = "../../../demos/live/c6_wifi.py";
    let wifi = env::var_os("C6_WIFI_FILE").unwrap_or_else(|| ".env".into());
    println!("cargo:rerun-if-changed={HELPER}");
    println!("cargo:rerun-if-changed={}", wifi.to_string_lossy());
    println!("cargo:rerun-if-env-changed=C6_WIFI_FILE");
    println!("cargo:rerun-if-env-changed=WIFI_SSID");
    println!("cargo:rerun-if-env-changed=WIFI_PASSWORD");
    // Keep secrets out of rustc arguments and Cargo's build script output.
    let status = Command::new("python3")
        .args(["-B", HELPER])
        .arg(wifi)
        .arg(env::var_os("OUT_DIR").unwrap())
        .status()
        .expect("run python3 to load local Wi-Fi settings");
    assert!(status.success(), "C6 Wi-Fi configuration failed");
}
