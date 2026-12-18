# Portable SDK and benchmarks

Use the same [Rust workload](../benchmarks/src/measure.rs) on POSIX, Embassy
and Zephyr. The SDK owns the wire format, Merkle tree and cryptography.
Applications provide clocks, entropy, storage and I/O. Keep board support and runtime wiring in
[platforms](../platforms/) within this repository. SDK crates have no dependency
on a board HAL. The [live recovery demo](quickstart.md#watch-a-power-cut)
uses POSIX and the [no_std NOR journal](batch.md#power-loss-on-nor-flash).
The [ESP32-C6-Pico application](#esp32-c6-pico-live-demo) runs an Embassy
publisher with synthetic samples.
The Embassy benchmark runs on a host and does not exercise C6 peripherals.

## Stream or buffer readings

[Choose storage and recovery](storage.md) for your application. Start with the core alone, retain one batch in RAM or supply a persistent backend. All three paths can run without an allocator.

`Batch::push` encodes one leaf at a time and updates a [434-byte Merkle accumulator](accumulator.md). It retains no array of past readings. An application can stream each sample to an [external archive](publication.md) for later proof generation. Budget separately for signing, hash scratch space, pending sends and recovery.

The ESP32-C6 example below keeps eight samples locally to send a complete batch in one frame. That buffer belongs to the example. Zenoh is one transport choice and lives outside the SDK crates.

## ESP32-C6-Pico live demo

Use the native USB port on a **4 MiB ESP32-C6-Pico** and a trusted 2.4 GHz
WPA2 network with DHCP. The [board crate](../platforms/embassy/esp32-c6-pico/)
uses the Wi-Fi startup pattern from
[zenoh-nostd at 4b29a72](https://github.com/fouge/zenoh-nostd/tree/4b29a72657b32ccb0604afcd68452641ff311baf/examples/embassy/esp).
The development shell provides Rust, espflash and pyserial. Install Espressif's
RISC-V GCC toolchain through ESP-IDF for the portable ML-DSA C code. The build
locates `riscv32-esp-elf-gcc` on PATH or under `$IDF_TOOLS_PATH/tools`
(default `~/.espressif/tools`). You can also set the target-specific CC and AR
variables below.

Inside `nix develop`, run `just board c6 test` for host checks without credentials.
For the board build, set `WIFI_SSID` and `WIFI_PASSWORD` in the ignored
`platforms/embassy/esp32-c6-pico/.env`. Use a passphrase of 8–63 bytes.
The build reads literal assignments, including quoted values and optional
`export`. A repository-root `.env` takes precedence over the board file.
You can also use `just board c6 build path/to/settings` or pass the path after the
port to `just board c6 live`. Missing settings fall back to environment variables.

**The firmware contains the Wi-Fi password in plaintext.** Keep the board,
build cache, ELF and application image private. Run `just board c6 build` to build
in `target/c6/riscv32imac-unknown-none-elf/release/`. The board uses an
isolated Cargo workspace. If set, `CARGO_TARGET_DIR` replaces `target`.
Rebuild and reflash to change networks.

**Flashing replaces the bootloader, partition table and application.** Check
the port before running this example. The launcher writes the firmware directly
without backing up the existing flash contents.

```sh
just board c6 live /dev/cu.usbmodem14401
```

Use `just board c6 flash /dev/cu.usbmodem14401` to flash the node without
starting a viewer. Once flashed, it can boot from a USB power supply.
The Pico joins Wi-Fi, obtains an IPv4 address by DHCP and synchronizes its
clock over SNTP. It starts collecting and signing without a serial connection
or a subscriber. USB and UART are optional log outputs.

### Network time

The default server is [time.cloudflare.com](https://developers.cloudflare.com/time-services/ntp/usage/).
Allow DNS and outbound UDP port 123. For an isolated LAN, set
`C6_NTP_SERVER` in the build environment to a local NTPv4 server's IPv4
address or hostname. For example, replace the example address before flashing.

```sh
C6_NTP_SERVER=192.0.2.10 just board c6 flash /dev/cu.usbmodem14401
```

The board checks the reply source, request ID, server status and timestamp.
Until the first valid reply it waits to sample and retries with backoff
from 16 seconds up to five minutes. It syncs once per boot and uses the
monotonic timer afterwards, even through Wi-Fi outages. Clock drift can
accumulate. SNTP is unauthenticated. A signature binds the reported time
to the reading but cannot establish clock accuracy.

### Attach over Wi-Fi

`just board c6 live` combines flashing and attachment. For an already flashed node,
run either command below on a computer on the same trusted network.

```sh
just board c6 attach
# Or specify the board's address if broadcasts are blocked
just board c6 attach 192.0.2.42
```

Open the dashboard at `http://127.0.0.1:8767/`. The first command sends a local
IPv4 broadcast on UDP port 7448 every two seconds for up to 90 seconds.
The Pico replies to the requesting host with the probe ID and its clock
status. The launcher uses the first ready responder's source address. Choose
an explicit IP if several nodes are present. Discovery is unauthenticated.
The local subscriber verifies signed batches against its own enrollment.

One Zenoh subscriber at a time connects directly over TCP port 7447.
Stop the viewer with Ctrl+C and attach again later. The Pico keeps signing.
Missed batches are not replayed. The subscriber retries the same IP after a
link interruption. Restart the viewer after a DHCP address change or board
reset, since this demo restarts its sequence at one on boot.

### Troubleshooting startup

| Symptom | What to check |
| --- | --- |
| No Pico discovered | Check the Wi-Fi network, client isolation and local UDP 7448. Try `just board c6 attach` with the IP from DHCP or the logs. |
| Pico waiting for SNTP | Check DNS and UDP 123, or build with a reachable local time server. |
| Repeated `CLOCK` requests | Older firmware still needs the USB clock. Flash the updated image once. |
| Repeated `RETRY` before association | Check the 2.4 GHz network and the settings used to build the image. |
| `ASSOCIATED` without `IP` | Check DHCP on the local network. |
| Clock synced but viewer offline | Check peer-to-peer TCP 7447 and close any other subscriber. |

### Pico logs

The firmware logs boot, Wi-Fi status, clock sync, IP address, readings, batch
seals and panics to both native USB and UART0 at 115200 baud (8N1).
Use the USB port once flashing finishes. To watch startup throughout
flashing and clock sync, connect a separate 3.3 V USB-UART adapter's RX to
[GPIO16 (pin 1)](https://www.waveshare.com/wiki/ESP32-C6-Pico) and GND to
pin 3. Leave the adapter's TX and power pins disconnected. Substitute your
adapter port below. This command only listens. Exit with Ctrl+C.

```sh
just board c6 logs /dev/cu.usbmodem14401
# Or use a separate UART adapter
just board c6 logs /dev/cu.usbserial-XXXX
```

The demo generates a synthetic temperature every second, starts at sequence
one on boot and signs batches of eight with public fixture keys. Both Ed25519
and reduced-RAM ML-DSA-65 run on the node. The two-frame visualization queue
drops older frames when full. Each sealed frame contains all eight disclosures.
The host checks them against the local enrollment. Watch for **Verified** and
select a leaf to inspect its path. No data survives reboot. This application
does not exercise the NOR journal, a physical sensor or production provisioning.
Signing runs synchronously on the executor and can delay network polling.
Validate Wi-Fi, timing and stack usage on hardware before using these settings
for continuous acquisition.

The [metadata URI](index.md#what-does-the-metadata-uri-point-to)
`urn:vertices:demo:esp32-c6:synthetic-temperature` names the synthetic
temperature stream. There is no file to fetch.

## Recover a batch over USB

What happens if the receiver saves readings 1–8 but the device never gets the reply? This separate ESP32-C6 test runs the [journal](storage.md), hybrid signing and [receipt verification](publication.md#when-can-the-device-delete-a-batch) on the board. It needs no Wi-Fi credentials or Zenoh connection.

**Flashing replaces the current demo firmware.** Connect the native USB Serial/JTAG port of a 4 MB ESP32-C6-Pico. In the development shell, substitute your serial port in the command below.

```sh
just board c6 delivery /dev/cu.usbmodem14401
```

1. The board creates eight synthetic readings with fixed test timestamps and signs the batch. The host supplies temporary files for the device's `BatchStorage` and `CursorStore` over USB.
2. An independent receiver stores the complete verified batch in a separate directory. The test drops its receipt, triggers a software reset on the C6 and restarts the receiver.
3. The board reopens its journal and resends the original bytes. The receiver recognizes the duplicate. The test returns a forged signature first. The board must send the same bytes again.
4. Only the valid signed receipt retires the batch. Expect **one archived batch** and **next sequence 9**.

**Board result, 18 December 2026.** An ESP32-C6-Pico (revision 0.2, 4 MB flash) connected to macOS over native USB passed this test. The receiver kept one batch across the restart and recognized both retries as duplicates. The board rejected the forged receipt and advanced to sequence 9 after the valid one.

The host originally timed out after reading the header for the first 256-byte journal slot. That body fills four 64-byte USB packets exactly. To end each transfer with a short packet before waiting for a reply, the [fixture](../platforms/embassy/esp32-c6-pico/src/lib.rs) now writes at most 63 bytes at a time. The host still reads exactly 256 bytes using the frame length. No padding enters the journal or the signed evidence.

The test uses public keys and seeds from the demo. The harness must stay running across the reset. It removes its temporary files on exit. To keep the journal on the Pico itself, use the [onboard NOR test](#recover-from-onboard-nor).

Run `just board c6 test` for the native simulation. CI runs the same firmware logic over pipes and restarts a process to model the board reset. To restore the Wi-Fi demo afterwards, run `just board c6 flash /dev/cu.usbmodem14401` with your configured Wi-Fi settings.

## Recover from onboard NOR

Can the Pico deliver exactly the same signed batch after losing power? The board stores readings, evidence and its sequence checkpoint on its own flash. The host runs the independent receiver and rejects any request to store or fetch device state over USB.

**Use a dedicated 4 MiB ESP32-C6-Pico.** Both commands replace the firmware and [partition table](../platforms/embassy/esp32-c6-pico/nor.csv) and reserve the last 12 KiB for this test. Use the native USB Serial/JTAG port. Each command starts a new eight-reading experiment with public fixture keys. First try an automatic reset.

```sh
just board c6 nor /dev/cu.usbmodem14401 reset
```

For the physical test use USB as the only power source. Leave the host program running throughout.

```sh
just board c6 nor /dev/cu.usbmodem14401 power
```

1. **Wait for “Disconnect USB power now”.** The receiver has synced readings 1–8 and stopped. The Pico is waiting for the missing receipt. All flash writes for the sealed batch have finished.
2. **Unplug the board for five seconds**, then reconnect it. The harness waits for the same USB serial number. The Pico records a power-on with a sealed batch pending before opening the serial connection can reset it again.
3. **Watch the retry.** The restarted receiver must recognize both retries as duplicates of the original upload. The first gets a forged signature. Only the valid receipt retires the batch.
4. **Check the final reboot.** Expect `Reboot confirmed empty journal at sequence 9.` The receiver must have exactly one batch. The harness deletes the temporary archive on exit.

### What survives on the Pico?

| Start | Size | What the board writes |
| --- | ---: | --- |
| `0x3fd000` | 4 KiB | Exact sealed evidence, including both signatures |
| `0x3fe000` | 4 KiB | Sixteen 256-byte slots, eight used here |
| `0x3ff000` | 4 KiB | Up to 31 checkpoint records and a separate power-on marker |

The [board adapter](../platforms/embassy/esp32-c6-pico/src/nor.rs) bounds the [NOR journal](batch.md#power-loss-on-nor-flash) to the first two sectors. The third sector holds an append-only log. Each 128-byte record includes the cursor and a SHA-256 checksum. The board programs the commit word last. A torn write consumes a slot without replacing the prior checkpoint. A committed record with a bad checksum stops recovery.

One run uses 11 records, from initial provisioning through eight appends, sealing and acknowledgement. Retiring the batch advances the cursor without scrubbing old bytes. A new run accepts erased storage or a completed fixture at sequence 9. It refuses to overwrite a pending batch. If the harness stops early, preserve the flash for inspection before reprovisioning. Reopening never initializes a missing checkpoint.

This bounded test log stops when full. Its checksum cannot prevent deliberate rollback of the chip. For deployment, use an [independently protected cursor](storage.md#separate-readings-from-security-state). The physical test cuts power while awaiting a receipt. Run `just board c6 test` for simulated cuts during checkpoint writes and `just test recovery` for journal fault injection.

**Board result, 18 December 2026.** The automated reset run passed on an ESP32-C6-Pico revision 0.2 with 4 MiB flash. Direct readback showed eight readings, 3,527 bytes of sealed evidence and a final checkpoint at sequence 9.

## Direct Zenoh telemetry

The [Zenoh adapter](../platforms/zenoh/src/lib.rs) uses a standalone Cargo
workspace. It pins the `fouge/zenoh-nostd` fork and the native example's
`async-net` revision. Run the [two-terminal demo](quickstart.md#connect-to-a-zenoh-publisher)
to test the publisher and receiver on a host. Build the Embassy library for
the ESP32-C6 instruction set with

```sh
cargo build --locked --release --lib --manifest-path platforms/zenoh/Cargo.toml --target riscv32imac-unknown-none-elf
```

For the board application, bring up Wi-Fi, DHCP, the Embassy network runner,
a time driver and a hardware-backed `getrandom` 0.2 implementation. Construct
`Config(WifiLink::new(stack).into())` and pass it with an Embassy channel's
dynamic receiver to `serve_wifi`. It listens for one subscriber on TCP port
7447 on all interfaces. Retry after disconnect with a delay. Use a private
test network. Budget for 6,144-byte socket buffers in both directions,
Zenoh codec buffers, the frame queue and signing stack. Measure actual peak
usage on the board before selecting a signing mode.

Publish one `Frame::encode(uptime, &[sample], &[])` after each committed
reading. At seal, pass every sample in sequence and the unchanged hybrid
evidence bytes. Use a bounded queue and nonblocking `try_send`. A full queue
can lose visualization updates. Keep the durable delivery path independent.
The dashboard's local subscriber verifies complete batches against its own
enrollment and serves the browser over loopback HTTP.

The demo topic is `vertices/demo/temperature/v1`. Its binary payload begins with
a one-byte row count and four-byte uptime in seconds. Zero means one preview
without evidence. Counts 1–8 carry that many rows followed by the SDK evidence.
Each row holds a 64-bit sequence, a 64-bit Unix timestamp in seconds, then
the exact UTF-8 Celsius payload (codec 1/1, up to 16 bytes) and URI (up to 128
bytes), each prefixed by a one-byte length. Integers are big endian. These
limits belong to the viewer. The SDK's canonical CBOR is unchanged.

The physical sensor, production key provisioning, flash recovery and radio
measurements remain board integration work.

## Run the benchmarks

Run from the SDK root. The POSIX and Embassy host commands work in the SDK
development shell. Zephyr additionally needs a configured Zephyr environment.

| Command | Runtime | What runs |
| --- | --- | --- |
| `just bench posix` | Linux or macOS | Paired trials with the monotonic host clock |
| `just bench embassy` | Embassy Rust executor on the host | Paired async trials with the Embassy time driver |
| `just bench zephyr` | Zephyr on QEMU RV32 | Paired trials with kernel cycle timing and main thread stack measurements |
| `just bench host` | Linux or macOS | Independent verification, scheduling checks, randomized baseline, journal and proof sizes |

Each paired run writes a validated `capture.csv` in
`${CARGO_TARGET_DIR:-target}/bench-<platform>/`. The console reports medians
and speedups. A dash means that the platform did not measure that quantity.
Host and emulator runs check functionality. Use a physical target to choose
latency, memory and energy budgets.

### POSIX

The host runner uses `std::time::Instant`. The separate randomized baseline
uses `/dev/urandom` and a temporary journal. For a service, use the Rust
crates directly or call the [fixed-buffer C API](#sign-a-batch-from-c).
Keep the durable checkpoint separate from the journal.

### Embassy

For a firmware crate, depend on `vertices-bench` with the `embassy` feature.
The [host example](../benchmarks/src/embassy.rs) uses Embassy's standard
library executor. On bare metal the library uses `no_std`. The board crate
selects its executor, time driver, panic handler and logging transport.
Inside a task, pass the public fixture signer and a synchronous report callback.

```rust
use vertices_bench::compare_embassy;
use vertices_crypto::software::SoftwareEd25519Signer;

let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
compare_embassy(&ed, |mode, trial, sample, evidence| {
    // Copy any fields you need before returning. The evidence buffer is reused.
    report(mode, trial, sample, evidence.len());
}).await?;
```

The task yields after each complete trial. Signing remains synchronous.
Use a dedicated executor if acquisition cannot wait through a signature.
Budget both the future's storage and the executor stack. For regular firmware
use the SDK signer directly with a provisioned secret and hardware randomness.
The benchmark's fixed keys and randomizers are public.

### Zephyr

Activate Zephyr with `ZEPHYR_BASE`, the target toolchain, Zephyr's Python
dependencies, CMake, Ninja, dtc and `qemu-system-riscv32`. Make Cargo, jq and
the `riscv32imac-unknown-none-elf` Rust target available in that shell.
`just bench zephyr` builds [the application](../benchmarks/zephyr/) and runs
one round on `qemu_riscv32`. The harness stops the emulator after the final
record. No command in this guide writes to a device.

For another board, use `west build -b "$BOARD" -d target/zephyr-board benchmarks/zephyr`.
CMake infers RV32IMAC and soft-float Cortex-M33 targets. For other instruction
sets, pass `-- -DVERTICES_RUST_TARGET=<matching-triple>` and install the
matching Rust target. Check the ABI against the board configuration.
The benchmark reserves 128 KiB of main thread stack. Its cycle counter
assumes a fixed frequency and less than one 32-bit wrap between reads.
The stack measurement is cumulative through each phase. On the tested
Zephyr 3.4 RV32 emulator build, the high-water usage was 44,268 B after the
reduced phase and 92,700 B after the full phase.

To use the SDK from an ordinary Zephyr C application, add the following
after `find_package(Zephyr)` and `project(...)`. Set `VERTICES_SDK` to the
checkout path. This links the production API without the benchmark fixtures.

```cmake
set(VERTICES_BATCH_RAM reduced)
add_subdirectory("${VERTICES_SDK}/crates" vertices-sdk)
target_link_libraries(app PRIVATE vertices::c_ffi)
```

### Compare ML-DSA memory configurations

Each run uses nine trials at each of 1, 5, 64 and 256 readings. It runs
36 reduced-memory trials followed by the same 36 in full mode. For trial
`t`, byte `i` of the 32-byte test randomizer is `t + i`. The runner verifies
both signatures and compares the SHA-256 digests of the encoded evidence
across modes. The comparison and output happen outside the timers.
The reported speedup is the median of 36 individual reduced/full ratios.
A value above one means full mode was faster.

The [reader](../scripts/bench-report.py) validates trial order, count,
evidence size and completion status. It also reads older numeric clock
labels, an unpaired baseline and power traces. For live progress, install
pyserial, start the listener before the round, then start the board application.
The listener opens an existing console without uploading an image.

```sh
python3 scripts/bench-report.py --file target/bench-posix/capture.csv
python3 scripts/bench-report.py --listen "$PORT" --compare --out target/board.csv
python3 scripts/bench-report.py --energy window.csv
```

For energy, export one gated window as chronological
`time_us,voltage_v,current_ma` rows. The trapezoidal integral includes idle
power. Record the measurement point, window boundaries and radio state.

For a separate bare-metal check, `just bench rv32` and
`just bench rv32-compare` use a painted stack in QEMU virt. They default to
`riscv64-unknown-elf-gcc` and its archiver. Override with
`CC_riscv32imac_unknown_none_elf` and `AR_riscv32imac_unknown_none_elf`.
`just bench m33` cross-compiles the Embassy library and C benchmark archive
with an Arm embedded toolchain. It needs `thumbv8m.main-none-eabi` and
typically `arm-none-eabi-gcc` and `arm-none-eabi-ar`.

## Select an SDK memory mode

The experimental [`vertices-crypto-portable`](../crates/vertices-crypto-portable/) Rust crate implements `MlDsa65Signer` and the hybrid `Verifier` without a heap. Choose one dependency declaration in the firmware's `Cargo.toml`. Adjust the relative path to your SDK checkout.

```toml
[dependencies]
# Reduced only (default)
vertices-crypto-portable = { path = "../vertices-sdk/crates/vertices-crypto-portable" }

# Full only
# vertices-crypto-portable = { path = "../vertices-sdk/crates/vertices-crypto-portable", default-features = false, features = ["full-ram"] }

# Both modes, selectable at runtime
# vertices-crypto-portable = { path = "../vertices-sdk/crates/vertices-crypto-portable", features = ["full-ram"] }
```

The default feature is `reduced-ram`. Cargo combines features requested by different dependencies. If both are enabled, `RamMode::default()` selects `Reduced`. In a full-only build it selects `Full`. Without either feature the provider falls back to reduced RAM. Use `cargo tree -e features -i vertices-crypto-portable` to inspect the firmware's resolved configuration.

For a dual-mode build, pass the desired mode to the constructor or change it on the existing signer. In a single-mode build, construct with `RamMode::default()` and omit the mode changes.

```rust
use vertices_crypto_portable::{PortableMlDsa65Signer, RamMode};

let mut pq = PortableMlDsa65Signer::from_seed(&seed, RamMode::Reduced, fill_random)?;
pq.set_ram_mode(RamMode::Full);
let evidence = buffer.sign(&header, &enrollment, &ed, &pq)?;
store.verify_evidence(&evidence, &pq.ram_mode())?;
pq.set_ram_mode(RamMode::Reduced);
```

Supply a provisioned secret `[u8; 32]` seed and a callback of type `FnMut(&mut [u8; 32]) -> Result<(), vertices_crypto::Error>`. Fill the entire buffer with fresh cryptographically secure randomness per signature. Return `Err(Error::SigningFailed)` if unavailable. The signer clears its expanded secret on drop. The application owns the seed. This software implementation is experimental and keeps key material in MCU memory.

Changing modes preserves the key, enrollment and wire format. It only changes how ML-DSA computes intermediate values. The host provider is independent. **Budget the task stack for the largest mode it can run.** Measure the peak on the actual task and leave headroom for the rest of the application.

Run `scripts/mldsa-source.sh` from the SDK checkout once to populate the Cargo cache and locate the locked C sources. The build looks them up offline with Bash, Cargo and jq. For an explicit source path, export `VERTICES_MLDSA_SRC` with that script's output. Use the pinned `aws-lc-sys 0.47.0` source because the adapter calls its internal ML-DSA ABI. The target needs a C compiler and archiver, selected by cc-rs through target-specific `CC` and `AR` variables. CMake passes its compiler and archiver automatically. The firmware links the portable C code without the AWS-LC runtime. Run `just test portable` in the SDK to check both single-mode builds and switching.

## Sign a batch from C

The [batch header](../crates/vertices-c-ffi/include/vertices_batch.h) exposes
`vertices_batch_sign` in the optional hybrid builds. Select one memory mode
before importing the SDK. Leave `VERTICES_BATCH_RAM` unset for the existing
single-observation API alone.

```cmake
set(VERTICES_RUST_TARGET riscv32imac-unknown-none-elf)
set(VERTICES_BATCH_RAM reduced) # or full
add_subdirectory(../vertices-sdk/crates vertices-sdk-crates)
target_link_libraries(my_app PRIVATE vertices::c_ffi)
```

For Cargo builds of `vertices-c-ffi`, enable `hybrid-reduced` or `hybrid-full`.
Run `scripts/mldsa-source.sh` in the SDK to cache the pinned C sources.

1. Provide the public Ed25519 key and a callback that signs the exact header
   bytes, a 32-byte ML-DSA-65 seed, and a callback that fills 32 bytes with
   fresh cryptographic randomness. Both callbacks return zero on success.
   The caller owns the seed and must clear it after use.
2. Pass 1–256 consecutive readings and a zero-based disclosure index. Use UTC
   seconds for timestamps and monotonic seconds since collection began for
   the 60-second deadline. Keep the payloads and URI bytes immutable throughout
   the call. Proof construction reads the inputs again to avoid a heap allocation.
3. Allocate a separate `vertices_batch_output_t`, preferably outside the task
   stack. Check for `VERTICES_STATUS_OK` before using either length. The
   proof buffer holds up to 4,111 bytes including the signed batch evidence.
   Send the selected payload and URI separately, preserving their exact bytes.
   Both output lengths are zero on failure.

The second buffer holds up to 2,062 bytes of public enrollment data. It proposes
an active epoch for sequences 1 through `UINT64_MAX`. Authenticate the keys
independently before pinning them. Subsequent verifications must use the
trusted record. The caller manages cursor persistence and replay policy.

## Batch size tradeoff

Each sample uses the [same test enrollment](../tests/fixtures/device.cbor), a fixed payload and URI, sequences starting at 1 and ten simulated readings per second. Nine runs per count include randomized ML-DSA signing. The table shows one **Apple Silicon host run** in release mode. Host timings cannot predict board latency.

| Readings | Build µs | Sign µs | Verify µs | Evidence B | Journal B | Upload B | B/reading | One proof B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 557 | 130 | 3,527 | 3,784 | 3,675 | 3,675.00 | 3,680 |
| 5 | 6 | 403 | 129 | 3,527 | 4,596 | 4,267 | 853.40 | 3,730–3,830 |
| 64 | 79 | 495 | 127 | 3,528 | 16,615 | 13,041 | 203.77 | 3,981–3,983 |
| 256 | 315 | 446 | 127 | 3,529 | 55,785 | 41,651 | 162.70 | 4,082–4,085 |

- Build covers sample hashing, Merkle accumulation and flush. Sign includes authorization and both signatures. Verify covers trust checks and both signatures. Key generation, random input acquisition, evidence encoding, journal I/O and selective proofs are outside those timers. ML-DSA rejection sampling introduces timing variation.
- Upload sums the canonical leaves plus one canonical evidence array. This byte budget excludes the original payloads, URI strings and transport framing. The journal includes record framing, key metadata, sealed evidence and acknowledgement. Retain the leaves locally or in an archive to generate future disclosures.
- The verifier checks a proof at every index. A self-contained proof repeats the signatures. A five-reading proof for index 4 is smaller than one for index 2 because its Merkle path is shorter.
- At 1 Hz with the default 60-second deadline, start by closing around 60 readings. Larger batches require a faster sample rate or a longer deadline. A 256-reading batch saves another 41 bytes per reading over 64 at the cost of more retention and delay.

## Key handling and release gates

Designing a new board? [Compare secure elements and TPMs](secure-hardware.md) and test the signing modes on a sample before selecting a part.

The [benchmark](../benchmarks/) uses the SDK portable provider and the mldsa-native C sources bundled with the locked aws-lc-sys dependency. By default it selects serial SHAKE and reduced-RAM arithmetic, uses tiny-keccak for SHAKE and ed25519-dalek for the software baseline. The host checks both signatures through `HostVerifier`. The two ML-DSA paths share upstream code. Keep the separate OpenSSL interoperability test. This benchmark configuration is unaudited and intended only for public fixtures. Production entropy must be evaluated separately.

The [SE050 adapter](../crates/vertices-crypto/src/se050.rs) implements raw EdDSASign for an already provisioned object using [NXP AN12413](https://www.nxp.com/docs/en/application-note/AN12413.pdf), sections 4.10.1.2 and 7.1. Check the [part configuration](https://www.nxp.com/docs/en/application-note/AN12436.pdf) for Ed25519 support. The adapter sends the exact header and reverses the two raw signature components separately. A middleware layer that already normalizes signatures must skip this conversion.

The host exercises that adapter with a simulated applet and real portable ML-DSA. A physical port must implement the selected applet session, secure messaging, authenticated provisioning and T=1 transport. Check the maximum header length, byte order, pin binding, access policy and rejection of an unauthorized host on the actual device. The board baseline uses software Ed25519. The test setup never provisions a secure element.

Even with SE050-backed Ed25519, MCU software can access the ML-DSA seed, expanded secret key and intermediate buffers. A compromised MCU may also invoke an authorized Ed25519 signing session. Evaluate isolated ML-DSA separately. Require on-chip generation, a demonstrably non-exportable key, signing the full canonical message with the correct context, a usable host API and measured throughput.

Before a production decision, repeat measurements with the intended radio and storage enabled, test restart and rollback recovery, verify secure boot and signed updates, and obtain an independent protocol and implementation review. Evaluate transport security separately. A valid signature authenticates a device statement and cannot establish sensor accuracy.

## ESP32-C6-Pico measurements

These historical captures predate the platform refactor. The legacy board
runner is available in Git at `05000d3`. Its timing and stack measurements
apply to those builds only.

### Paired signing comparison

The [paired capture](../benchmarks/results/esp32-c6-pico-160mhz-compare.csv) records a 22-second RAM-only run at 160 MHz on 14 December 2026. Both configurations verified all 36 samples and produced matching evidence digests for every pair. The [comparison procedure](#compare-ml-dsa-memory-configurations) fixes the keys, batch and signing randomness for each pair.

| Measurement | Reduced RAM | Full |
| --- | ---: | ---: |
| Median hybrid signing time | 245.154 ms | 114.823 ms |
| Slowest observed hybrid signature | 714.829 ms | 244.079 ms |
| Median hybrid verification time | 61.048 ms | 60.831 ms |
| Peak main task stack through each phase | 39,284 B | 91,492 B |

Full-memory signing was faster in **36 of 36 pairs**. The median of the individual speedups was **2.126×**, ranging from 1.059× to 2.929×. The same trial was slowest in both modes. Its signing time fell by 470.750 ms. These observations do not establish an upper bound. Verification changed little at 1.004×.

| Readings | Median paired signing speedup | Reduced total ms | Full total ms |
| ---: | ---: | ---: | ---: |
| 1 | 2.072× | 288.245 | 170.727 |
| 5 | 2.068× | 297.381 | 176.670 |
| 64 | 2.181× | 352.318 | 213.183 |
| 256 | 2.184× | 456.894 | 315.613 |

Each total is the median of nine per-sample sums of build, sign and verify times. At 64 readings, close to a minute at 1 Hz, the full implementation saved about 139 ms per batch. At 256 readings, building the batch alone took 138 ms, longer than the median full-memory signing time.

The comparison reserved 131,072 B of stack and left 39,580 B unused at peak. Starting and minimum free heap both measured 144,180 B. The **52,208 B** increase in observed stack use matches the QEMU difference. The comparison image contains both implementations and reserves a larger stack than the baseline, so the difference in free heap between images cannot isolate the cost of switching modes.

Replay both captures without a board.

```sh
python3 scripts/bench-report.py --file benchmarks/results/esp32-c6-pico-160mhz-compare.csv
python3 scripts/bench-report.py --file benchmarks/results/esp32-c6-pico-160mhz.csv
```

### Randomized reduced-RAM baseline

The [raw capture](../benchmarks/results/esp32-c6-pico-160mhz.csv) contains nine samples per batch size from one RAM-only run on 14 December 2026. Both Ed25519 and ML-DSA-65 ran in software. Each cycle built a fresh batch, signed one header and verified both signatures against the pinned enrollment.

| Readings | Build ms | Sign ms | Verify ms | Total ms | Total per reading ms | Slowest sign ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0.439 | 109.157 | 61.040 | 170.635 | 170.635 | 602.345 |
| 5 | 2.601 | 217.037 | 61.063 | 280.701 | 56.140 | 547.877 |
| 64 | 34.533 | 191.973 | 61.243 | 287.748 | 4.496 | 669.238 |
| 256 | 138.463 | 69.951 | 61.051 | 269.466 | 1.053 | 255.681 |

Build, sign and verify are medians. Total is the median of the three timed phases summed **within each sample**. Dividing by the reading count gives the amortized cost. Collection time, I/O and network transmission are excluded. The benchmark simulates 10 Hz timestamps without waiting between readings.

Across all 36 cycles, verification stayed between 61.039 and 61.250 ms. Signing ranged from 69.943 to 669.238 ms, with a median of 146.029 ms. Randomized ML-DSA signing can require several attempts. Nine samples per group cannot establish a worst case or show that a larger batch signs faster. At 10 Hz, the longest observed sign spans almost seven sample periods. Keep acquiring readings while the previous header is being signed.

### Memory and execution

The [Waveshare ESP32-C6-Pico](https://docs.waveshare.com/ESP32-C6-Pico) has 512 KiB of high-performance SRAM and 4 MiB of flash. The standalone reduced-RAM benchmark configured the CPU for 160 MHz and reserved 64 KiB for the FreeRTOS main task. The benchmark excludes Wi-Fi, TLS, a persistent MCU journal and external key transport.

| Measurement | Result | Scope |
| --- | ---: | --- |
| Normal application binary | 255,024 B | ESP-IDF build, excluding bootloader and partition table |
| RAM-only binary | 224,896 B | Three RAM segments validated with esptool |
| RAM build ELF text + data + BSS | 228,880 B | Static footprint before task stacks and runtime allocation |
| Stack watermark | 35,912 B | QEMU RV32 virt, 36 sign/verify cycles, 64 KiB painted stack |
| C6 main task peak stack | 35,620 B | 54.4% of 65,536 B, with 29,916 B unused |
| C6 minimum free heap | 234,020 B | Same as at the start of the monitored round |
| Energy per batch | Pending | External voltage/current trace required |
| Cortex-M33 | Static library compiled | No STM32U5 board run |

The board used 292 B less stack than the QEMU run. The 64 KiB reservation fits the reduced-RAM run. The full implementation exceeded that budget by 25,956 B in the comparison. Equal starting and minimum free heap readings show no observed drop during this round. They do not measure startup allocations.

The original QEMU run used the same RISC-V Rust library and C arithmetic as the C6 build. It checked all four evidence sizes with reproducible test randomness. It omitted ESP-IDF, FreeRTOS, interrupts, peripherals and real entropy. Its stack watermark is an observed value, not a worst-case bound. The portable crypto path uses fixed buffers. FreeRTOS, logging and the heap instrumentation have separate runtime costs.

The sample build used ESP-IDF 6.1, Espressif GCC 15.2.0, Rust 1.98.1 for RV32, QEMU 8.1.1 and Rust 1.99.1 on the host. The flake selects Rust 1.99.1 for both targets. Compiler and IDF changes may alter the numbers. The Cortex-M33 compile used Clang with Arm GNU 11.3 headers and LLVM ar.
