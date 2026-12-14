#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Resolve the exact portable C sources whose internal ABI the Rust FFI uses.
host="$(rustc -vV | sed -n 's/^host: //p')"
manifest="$(cargo metadata --locked --format-version 1 --filter-platform "$host" |
    jq -er '.packages[] | select(.name == "aws-lc-sys" and .version == "0.47.0") | .manifest_path')"
source_dir="$(dirname "$manifest")/aws-lc/crypto/fipsmodule/ml_dsa/mldsa"
test -f "$source_dir/mldsa_native_bcm.c" || { echo "Missing portable mldsa-native source" >&2; exit 1; }
printf '%s\n' "$source_dir"
