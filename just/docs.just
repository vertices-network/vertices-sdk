set working-directory := '..'

# Generate the public library reference including optional signing and C batch APIs.
[private]
api:
    scripts/mldsa-source.sh > /dev/null
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --lib --no-deps --features vertices-crypto-host/software,vertices-c-ffi/hybrid-reduced,vertices-c-ffi/journal

# Build a standalone Pages artifact, including the browser SDK and agent exports.
build: api
    cargo build --locked --release --target wasm32-unknown-unknown -p vertices-crypto --features software --example playground
    python3 -B docs/site/build.py

# Check the public guides, agent links, protocol vectors and browser implementation.
check: build
    cargo test --locked --doc --workspace --features vertices-crypto-host/software,vertices-c-ffi/hybrid-reduced,vertices-c-ffi/journal
    cargo test --locked -p vertices-core
    python3 -B docs/site/check.py
    node --check target/site/assets/site.js
    node docs/site/check-tools.mjs

# Serve the built site locally. Re-run just docs build after edits.
[default]
serve: build
    python3 -m http.server 4321 --bind 127.0.0.1 --directory target/site
