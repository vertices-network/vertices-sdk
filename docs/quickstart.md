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

## Watch a power cut

In the SDK development shell, run `just live` and open
`http://127.0.0.1:8765/` in a browser. The POSIX process produces one
**simulated** temperature per second. It signs every eight readings with
public test keys. No board, RPC endpoint or wallet is needed.

1. Choose **Live batch** to see the provisional SHA-384 root change as new
   readings arrive. Select a row to pause auto-follow and trace its path.
   **Last signed** shows a completed batch. **Inspect full evidence** shows
   the original payload, URI, sibling hashes and both signatures.
2. Choose **Cut power** midway through a batch, then **Restore power**.
   The supervisor kills and restarts the process. A partial batch closes
   on recovery. Compare the sequence numbers and verified count.
3. Choose **Drop next ACK**. After delivery the node stops before recording
   confirmation. Restore power to replay the same signed evidence. The
   duplicate counter increments without accepting the readings twice.

The Rust node signs with the portable provider and checks every proof with
the host verifier against a pinned fixture. The browser independently rebuilds
the root and selected path from leaf hashes. Each reading doubles as a
heartbeat. The view goes offline after three seconds of silence or immediately
when power is cut. A disconnected viewer cannot report node health.

This local exercise retains ten signed batches in the viewer. Its POSIX
checkpoint supports process restart but cannot prevent deliberate rollback.
Stopping the supervisor with Ctrl-C clears the temporary partition and
receiver state. Run `just live-test` for the process test and
`just recovery-test` for [flash fault injection](batch.md#power-loss-on-nor-flash).
