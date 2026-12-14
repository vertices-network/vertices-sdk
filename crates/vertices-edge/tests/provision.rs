#![cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn provisioning_uses_keystore_without_forwarding_secrets() {
    let dir = std::env::temp_dir().join(format!("vertices-edge-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let stub = dir.join("base-cast");
    fs::write(&stub, r#"#!/bin/sh
set -eu
test -z "${DEPLOYER_PRIVATE_KEY-}${EDGE_PROVISIONING_TOKEN-}${BASE_SEPOLIA_RPC_URL-}"
test "$ETH_RPC_URL" = "https://rpc.invalid/test"
case "$*" in *sensitive*|*--private-key*|*rpc.invalid*) exit 1 ;; esac
case "$1" in
  chain-id) echo 84532 ;;
  call) echo 0x1111111111111111111111111111111111111111 ;;
  wallet|send)
    case "$*" in *"--keystore store --password-file passfile"*) ;; *) exit 2 ;; esac
    if [ "$1" = wallet ]; then echo 0x1111111111111111111111111111111111111111; else echo sent; fi ;;
  *) exit 3 ;;
esac
"#).unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o700)).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_edge"))
        .env_clear()
        .env("PATH", &dir)
        .env("DEPLOYER_PRIVATE_KEY", "sensitive")
        .env("EDGE_PROVISIONING_TOKEN", "sensitive")
        .env("BASE_SEPOLIA_RPC_URL", "https://rpc.invalid/test")
        .env("DEPLOYER_KEYSTORE", "store")
        .env("DEPLOYER_PASSWORD_FILE", "passfile")
        .args([
            "provision",
            "--device-id",
            &format!("0x{}", "01".repeat(16)),
            "--ed25519-public-key",
            &format!("0x{}", "02".repeat(32)),
            "--evm-address",
            &format!("0x{}", "03".repeat(20)),
        ])
        .output()
        .unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(result.stdout.ends_with(b"sent\n"));
}
