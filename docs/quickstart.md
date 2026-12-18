# Verify your first reading

Run a five-reading batch on your computer. You need Git and Nix with flakes enabled. The first build downloads dependencies. Verification runs locally.

## Run the demo

Clone the SDK and enter the development shell. If you already have this revision, start in the SDK root and skip the first two commands.

```sh
git clone https://github.com/vertices-network/vertices-sdk.git
cd vertices-sdk
nix develop
just demo batch
```

The simulator signs one header with Ed25519 and ML-DSA-65. It discloses **reading 3** at index 2. Look for `verified: Ed25519 + ML-DSA-65` and `sequence=3, index=2, count=5`. The verifier checks the evidence without recording this reading as new.

Run `just` to see the starter commands. Use `just --list` for the main groups,
`just --list test` for targeted checks or `just --list --list-submodules` for
the full list.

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
| `uri.bin` | Exact bytes of the [metadata URI](index.md#what-does-the-metadata-uri-point-to). For reading 3, `ipfs://vertices-demo/reading-3.json` is a placeholder. The simulator writes the URI without publishing a JSON file. |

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
public test keys. No board is needed.

1. Choose **Live batch** to see the provisional SHA-384 root change as new
   readings arrive. Select a row to pause auto-follow and trace its path.
   **Last signed** shows a completed batch. **Inspect full evidence** shows
   the original payload, URI, sibling hashes and both signatures.
2. Choose **Cut power** midway through a batch, then **Restore power**.
   The supervisor kills and restarts both processes. A partial batch closes
   on recovery. Compare the sequence numbers and verified count.
3. Choose **Drop next ACK**. After delivery the node stops before recording
   confirmation. Restore power to replay the same signed evidence. The
   duplicate counter increments without accepting the readings twice.

The Rust node signs with the portable provider. A separate Rust receiver
checks the entire batch against a pinned fixture and saves the evidence and
readings before [signing a receipt](publication.md#when-can-the-device-delete-a-batch).
The node rejects an incorrect signature and keeps its sealed batch for retry. The browser independently rebuilds
the root and selected path from leaf hashes. Each reading doubles as a
heartbeat. The view goes offline after three seconds of silence or immediately
when power is cut. A disconnected viewer cannot report node health.

This local exercise retains ten signed batches in the viewer. Its POSIX
checkpoint supports process restart but cannot prevent deliberate rollback.
Stopping the supervisor with Ctrl-C clears the temporary partition and
receiver state. Run `just test live` to drop the first receipt, restart both
processes and check that readings 1–8 are stored once before 9 arrives. Run
`just test recovery` for [flash fault injection](batch.md#power-loss-on-nor-flash).
To repeat the lost receipt experiment on a Pico, follow the
[onboard NOR power cut](embedded.md#recover-from-onboard-nor) walkthrough.

## Connect to a Zenoh publisher

This optional example uses Zenoh. You can [choose a different transport](publication.md#choose-a-transport) without changing the signed data.

Use two terminals in the SDK development shell. First start the synthetic
publisher on loopback with `just live publisher`. In the second terminal, run

```sh
just live zenoh 127.0.0.1:7447 tests/fixtures/device.cbor
```

Open `http://127.0.0.1:8766/`. The dashboard's local Rust subscriber connects
directly to the publisher over TCP. No router or cloud account is required.
The dashboard shows the endpoint and disables power and ACK controls. Stop the
publisher to see the connection go offline. The subscriber retries automatically.
The synthetic publisher starts its sequence at one on each launch. Restart the
viewer to start a fresh test session if you reset the publisher's sequence.

For the [ESP32-C6-Pico demo](embedded.md#esp32-c6-pico-live-demo), `just board c6 live`
embeds local Wi-Fi credentials, flashes the board and discovers it over Wi-Fi.
The board sets its clock using SNTP. Once flashed, it can run on external
power with no viewer attached. Run `just board c6 attach` to [join over Wi-Fi](embedded.md#attach-over-wi-fi)
without USB. The dashboard runs on port 8767.
For other publishers, use their IPv4 address and independent enrollment file.
The test fixture uses public keys with **public signing seeds**. Anyone can
sign as that test identity. Use this unencrypted demo only on a trusted link.

The receiver checks both signatures and every disclosure before displaying
**Verified**. The first signed batch sets a session cursor, so joining late works.
The cursor and recent digests live in memory. An old valid batch can be replayed
into a new session. Heartbeats, provisional readings and reported uptime are
unauthenticated. This read-only viewer never acknowledges delivery or authorizes
the node to erase a journal entry. Run `just test zenoh` to test the link.
