# Verify your first reading

Run a five-reading batch on your computer. You need Git and Nix with flakes enabled. The first build downloads dependencies. Verification runs locally without a wallet, board or RPC endpoint.

## Run the demo

Clone the SDK and enter the development shell. If you already have this revision, start in the SDK root and skip the first two commands.

```sh
git clone https://github.com/vertices-network/vertices-sdk.git
cd vertices-sdk
nix develop
just batch-demo
```

The simulator signs one header with Ed25519 and ML-DSA-65. It discloses **reading 3** at index 2. Look for `anchor: unchecked (offline)`. That is expected because this demo verifies the device evidence without asking a blockchain for a receipt.

## Inspect the files

To choose your own index, start with a fresh output directory. Keep the enrollment pin separate from the files delivered by the simulator.

```sh
cargo run -p vertices-sim -- batch --count 5 --index 2 --out target/first-reading
ls target/first-reading
```

| File | Purpose |
| --- | --- |
| `proof.cbor` | One canonical leaf, index, sibling hashes and signed evidence |
| `payload.bin` | Original sensor bytes |
| `uri.bin` | Exact metadata URI bytes |

## Check the proof

```sh
verify_first() {
    cargo run -p vertices-verify -- batch \
        --trust tests/fixtures/device.cbor \
        --proof target/first-reading/proof.cbor \
        --payload "$1" --metadata-uri-file target/first-reading/uri.bin
}
verify_first target/first-reading/payload.bin
```

The pin contains public simulator keys. Anyone can reproduce the corresponding signing keys. Use this identity only for tests.

## Change one byte

```sh
cp target/first-reading/payload.bin target/first-reading/changed.bin
printf x >> target/first-reading/changed.bin
verify_first target/first-reading/changed.bin
```

The last command must fail. The extra byte changes the payload digest even though both signatures on the header remain valid. Compare [other proof paths](merkle.md) or [enable replay checks](hybrid.md#historical-checks-and-ingestion).
