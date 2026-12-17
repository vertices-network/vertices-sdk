set working-directory := '..'

[private]
@default:
    {{quote(just_executable())}} --list demo

# Disclose only the third of five readings and verify it locally.
batch:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p target
    out="$(mktemp -d target/batch.XXXXXX)/reading-3"
    cargo run --quiet --locked -p vertices-sim -- batch --count 5 --index 2 --out "$out"
    cargo run --quiet --locked -p vertices-verify -- batch --proof "$out/proof.cbor" --trust tests/fixtures/device.cbor --payload "$out/payload.bin" --metadata-uri-file "$out/uri.bin"
