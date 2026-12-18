# Vertices SDK

Vertices devices commit sensor readings to a SHA-384 Merkle tree and sign the canonical CBOR batch header. The simulator and verifier support offline selective disclosure with [Ed25519 and ML-DSA-65](docs/hybrid.md) using locally pinned device keys.

The [batch format](docs/batch.md) replaces the old map encoding. Rebuild C callers with the new buffer limits. Provision verification keys independently of the device data.

The minimal embedded path needs no filesystem, flash partition, RTOS, network stack or heap. Use `vertices-core` alone to accumulate readings. For local retention, `RamJournal::<8>::new(device, first, 60)` starts an eight-slot session. See [storage and recovery](docs/storage.md) for the Rust and C APIs and reset guarantees.

## Developer documentation

Start with the [quickstart](docs/quickstart.md), [security model](docs/security.md)
or [AI agent guide](docs/agents.md). The [overview](docs/index.md) links to the
protocol and integration guides.

Inside `nix develop`, run `just docs` and open [localhost:4321](http://127.0.0.1:4321/).
Run `just docs build` after edits. The static output in `target/site` includes the
Rustdoc libraries, browser playground and Markdown exports.
`just docs check` builds and verifies the site, examples,
anchors and interactive protocol vectors. Override `DOCS_URL` to set the
absolute link prefix for agent exports.

Edit the Markdown in `docs/`. Register new pages in `docs/site/build.py`.
The site renders diagrams from `docs/site/diagrams.py`, including native
equivalents of the Mermaid blocks in the GitHub guides. Keep both in sync.

### Publish with GitHub Pages

In the SDK repository settings select **Pages → Build and deployment → GitHub Actions**.
The [documentation workflow](.github/workflows/documentation.yml) checks pull
requests and runs Chrome against the built site. Pushes to `main` and manual
runs on `main` publish the checked artifact through the `github-pages`
environment.

The workflow discovers the Pages URL at build time. For a dedicated host,
verify the domain, configure `docs.vertices.network` as this project's Pages
domain, and point the DNS CNAME for `docs` to `vertices-network.github.io`.
Enable HTTPS once provisioned and rerun the workflow on `main` to refresh
absolute URLs. The organization website stays in its own repository.

## What this repository provides

- `vertices-core`: allocation-free canonical-CBOR observation envelopes and hashing primitives for constrained devices.
- `vertices-storage` is optional. [Choose RAM, a NOR partition or a custom backend](docs/storage.md). Persistent recovery requires an independent trusted checkpoint. The host file journal retains history.
- `vertices-receiver` verifies and stores complete batches on a host and issues [signed delivery receipts](docs/publication.md#when-can-the-device-delete-a-batch).
- `vertices-crypto` coordinates both signatures and checks device enrollment, epochs, sequence ranges and revocation without allocating.
- `vertices-crypto-portable` provides an experimental `no_std` ML-DSA-65 signer and hybrid verifier with [selectable RAM usage](docs/embedded.md#select-an-sdk-memory-mode).
- `vertices-crypto-host` provides desktop verification and a feature-gated software signer for testing.
- `vertices-crypto-platform` connects Rust and C callers to externally managed Ed25519 keys.
- `vertices-sim` and `vertices-verify`: a reference device and an independent verification CLI.

The simulator uses public test seeds. Provision unique device keys before deploying hardware. See the [engineering roadmap](vertices-network-12-month-plan.md) for the next field tests.

## Development environment

The Nix flake pins the Rust toolchain, embedded targets and tools used by the demos and documentation.

```sh
nix develop
just check
```

Install Nix with flakes enabled before running these commands.

`just check` runs the workspace tests, bare-metal checks, recovery tests, signature interoperability tests, CLI checks and host benchmarks. CI also runs the ESP32-C6 host tests and Zenoh integration tests.

### Find a command

Run `just` for a short menu or `just --list` for the eight entry points. Run
`just --list test` or `just --list board c6` to explore a group. Use
`just --list --list-submodules` for the full command reference.

| Task | Example |
| --- | --- |
| Enter the development environment from a host with Just and Nix | `just shell` |
| Sign a batch and verify one reading | `just demo batch` |
| Start the local dashboard | `just live` |
| Run the main checks | `just check` |
| Test a single subsystem | `just test crypto` |
| Compare signing modes | `just bench posix` |
| Run board tests on the host | `just board c6 test` |
| Build and serve the guides | `just docs` |

## Watch a sensor recover

Run `just live` inside the development shell and open `http://127.0.0.1:8765/`.
Watch a simulated POSIX node sign readings, select a leaf to trace its Merkle
path, then cut power or drop the next acknowledgement. See the [walkthrough](docs/quickstart.md#watch-a-power-cut)
and [platform boundary](platforms/README.md). Run `just test recovery` and `just test live`
to exercise simulated NOR failures and actual process restarts.

For a [USB recovery test](docs/embedded.md#recover-a-batch-over-usb), run
`just board c6 delivery <port>`. This replaces the demo firmware and uses
host-backed storage. Run `just board c6 test` to simulate it without a board.

For [onboard NOR recovery](docs/embedded.md#recover-from-onboard-nor), run
`just board c6 nor <port> reset` or `just board c6 nor <port> power` on a
dedicated 4 MiB Pico. Both replace the firmware and partition table. In power
mode, wait for the disconnect prompt before unplugging USB.

For a direct connection, run `just live publisher` and, in a second shell,
`just live zenoh 127.0.0.1:7447 tests/fixtures/device.cbor`. Open
`http://127.0.0.1:8766/` for the [read-only Zenoh view](docs/quickstart.md#connect-to-a-zenoh-publisher).
This example uses a synthetic host publisher. The [ESP32-C6-Pico guide](docs/embedded.md#esp32-c6-pico-live-demo)
covers standalone boot, SNTP and UART logs. Flash once with `just board c6 flash <port>`,
then run `just board c6 attach` over Wi-Fi whenever you want to view the readings.
Keep the firmware private because it embeds local Wi-Fi credentials.

## Verify one reading from a batch

Run `just demo batch` inside `nix develop`. The simulator signs five readings once with each key and exports only the third reading, its metadata URI and an inclusion proof. The verifier checks the proof against a separately pinned test device. The demo leaves the three files in the printed directory.

See the [offline walkthrough](docs/hybrid.md#offline-selective-disclosure) for multiple disclosures and optional replay protection. Run `just test batch` to exercise both CLIs and the independent Python reconstruction. CI includes this test in `just check`.

## Archive signed evidence

Use [the evidence export](docs/publication.md#export-signed-evidence) to save the exact header and signatures shared by all readings in a batch. Keep the canonical leaves, payloads and URI bytes to reconstruct and disclose individual readings later.

## Evaluate embedded targets

The portable SDK defaults to reduced RAM. [Build full-only or enable runtime switching](docs/embedded.md#select-an-sdk-memory-mode) when the signing task has enough stack. Run `just test portable` to test all three builds.

Run the [same hybrid benchmark](docs/embedded.md#run-the-benchmarks) on three runtimes.

| Command | Runtime |
| --- | --- |
| `just bench posix` | Linux or macOS |
| `just bench embassy` | Embassy Rust executor with the host time driver |
| `just bench zephyr` | Zephyr on QEMU RV32 in a Zephyr development environment |

Each run verifies 36 matched pairs and saves a CSV. Use `just bench host` for independent verification, journal and disclosure sizes. The [platform guide](docs/embedded.md) covers bare-metal Embassy, Zephyr C integration and historical board measurements.

## Check the Merkle primitives

The `vertices_core::merkle` module computes SHA-384 roots and verifies inclusion for batches of 1–256 raw leaves. The [streaming accumulator](docs/accumulator.md) occupies 434 bytes, excluding hash scratch space. A proof carries at most eight sibling hashes (384 bytes). Keep the original leaves locally or in an [external archive](docs/publication.md) to generate proofs and authenticate the count alongside the root.

Run the host tests and bare-metal checks inside `nix develop`. The shell includes the `thumbv8m.main-none-eabi` target.

```sh
cargo test -p vertices-core -p vertices-storage
cargo test -p vertices-crypto-host --features software
just test crypto
just test core
```

## Sign one reading with Ed25519

```sh
nix develop
cargo run -p vertices-sim
```

The simulator prints a signed observation and its SHA-256 fingerprint. Follow the [single-reading walkthrough](docs/observation-flow.md) to verify the original payload with an independently pinned public key.
