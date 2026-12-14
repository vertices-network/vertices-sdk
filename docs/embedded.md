# Embedded feasibility

**Keep the ESP32-C6-Pico for the prototype.** Try full-memory ML-DSA in the next build with Wi-Fi, TLS and persistent storage. The median signing speedup was 2.126×, with about 51 KiB of extra peak task stack use. Keep the reduced-RAM option for tighter memory budgets. For a 1 Hz sensor, keep the 60-second flush deadline and run signing separately from sampling.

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

Changing modes preserves the key, enrollment and wire format. It only changes how ML-DSA computes intermediate values. The host provider is independent. **Budget the task stack for the largest mode it can run.** Switching back to reduced RAM does not shrink an existing FreeRTOS stack reservation. The C6 harness uses 64 KiB for reduced-only and 128 KiB for both. Measure your own call paths before reducing those reservations.

Run `scripts/mldsa-source.sh` from the SDK checkout once to populate the Cargo cache and locate the locked C sources. The build looks them up offline with Bash, Cargo and jq. For an explicit source path, export `VERTICES_MLDSA_SRC` with that script's output. Use the pinned `aws-lc-sys 0.47.0` source because the adapter calls its internal ML-DSA ABI. The target needs a C compiler and archiver, including `riscv32-esp-elf-gcc` and `riscv32-esp-elf-ar` for the C6. The firmware links the portable C code without the AWS-LC runtime. Run `just portable-test` in the SDK to check both single-mode builds and switching.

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
The C6 build needs the ESP RISC-V GCC toolchain on your path.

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

## ESP32-C6-Pico measurements

The physical captures below predate extraction of the SDK provider. The refactored harness passed RV32 emulation with a 41,976 B peak for the standalone reduced build and 40,696 B then 89,144 B for the comparison. These are separate builds with different call frames. Physical timing and stack measurements for the refactored provider remain pending.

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
python3 scripts/run-c6-bench.py --file benchmarks/results/esp32-c6-pico-160mhz-compare.csv
python3 scripts/run-c6-bench.py --file benchmarks/results/esp32-c6-pico-160mhz.csv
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

## Memory and execution

The [Waveshare ESP32-C6-Pico](https://docs.waveshare.com/ESP32-C6-Pico) has 512 KiB of high-performance SRAM and 4 MiB of flash. The standalone reduced-RAM benchmark configures the CPU for 160 MHz and reserves 64 KiB for the FreeRTOS main task. The benchmark excludes Wi-Fi, TLS, a persistent MCU spool and external key transport.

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

The QEMU run uses the same RISC-V Rust library and C arithmetic as the C6 build. It checks all four evidence sizes with reproducible test randomness. It omits ESP-IDF, FreeRTOS, interrupts, peripherals and real entropy. Its stack watermark is an observed value, not a worst-case bound. The portable crypto path uses fixed buffers. FreeRTOS, logging and the heap instrumentation have separate runtime costs.

The sample build used ESP-IDF 6.1, Espressif GCC 15.2.0, Rust 1.98.1 for RV32, QEMU 8.1.1 and Rust 1.99.1 on the host. The flake selects Rust 1.99.1 for both targets. Compiler and IDF changes may alter the numbers. The Cortex-M33 compile used Clang with Arm GNU 11.3 headers and LLVM ar.

## Reproduce the measurements

Run `just bench-host` in the SDK development shell. It exercises the portable implementation, checks signatures with the host provider, tests a software SE050 response and measures a real host journal. The test-only software keys are public.

For the C6, activate ESP-IDF 6.1 in a shell with Rust's `riscv32imac-unknown-none-elf` target, Cargo, jq and just. The flake supplies the Rust target. The Espressif environment supplies the C compiler, Python environment, pyserial and esptool.

```sh
just bench-c6           # Build the RAM image
just bench-c6-size      # Build the ordinary app for size comparison
just bench-rv32         # Optional, requires qemu-system-riscv32
```

All three commands leave the board untouched. For a Cortex-M33 library build, use `just bench-m33` with `thumbv8m.main-none-eabi` and an Arm embedded C compiler.

### Capture a physical run

Select the board's Espressif USB serial/JTAG port. The following command **resets the running application** and uses [esptool load-ram](https://docs.espressif.com/projects/esptool/en/latest/esp32c6/esptool/advanced-commands.html#load-a-binary-to-ram-load-ram). It never writes flash. A board that restricts ROM downloads may reject the image. Keep the existing security configuration.

```sh
python scripts/run-c6-bench.py --port /dev/cu.usbmodem14401
python scripts/run-c6-bench.py --file target/bench-c6-ram/capture.csv
```

Live progress goes to stderr. Each sample shows the elapsed time, sample number, batch size, build/sign/verify times and evidence size. During quiet periods the runner reports its current stage every five seconds. The 180-second capture timeout starts when the RAM upload finishes and the runner begins listening.

The runner keeps the same USB serial connection open from the ROM upload through capture. Two `TG0_WDT_HPSYS` resets with `SPI_FAST_FLASH_BOOT` in five seconds stop capture early. Power-cycle the board with BOOT released. Check that the installed firmware starts normally before retrying `--port`. A reset loses the RAM application. If the board loops on a cold boot with no monitor running, investigate flash boot separately.

If you interrupted the monitor and the RAM application is still running, use `python scripts/run-c6-bench.py --listen /dev/cu.usbmodem14401` to reconnect without uploading again. Close any other monitor using that port first.

The firmware repeats the benchmark so the monitor can attach after the download. The script captures one complete round and prints medians, the slowest observed sign, the main task's high-water mark and free heap before and during the run. Press Reset afterward to resume the installed firmware. A failed signature check or incomplete round invalidates the run.

For energy, capture the whole board supply with an external instrument. Isolate a single operating window on the trace and export `time_us,voltage_v,current_ma` in chronological order. Run `python3 scripts/run-c6-bench.py --energy window.csv`. The trapezoidal integral includes idle power. Record the measurement point, window boundaries and radio state. Do not infer energy from CPU frequency or host timing.

## Compare ML-DSA memory configurations

The default image uses `MLD_CONFIG_REDUCE_RAM`. It regenerates intermediate values to keep the signing stack small. The comparison image also links the full implementation, which keeps more intermediate values in memory. Both use the same portable C source, compiler options, SHAKE implementation and Ed25519 signer.

Run the comparison from an activated ESP-IDF environment. Only the `--port` step resets the application and loads the image into RAM.

```sh
just bench-rv32-compare  # Optional stack check in QEMU
just bench-c6-compare
python scripts/run-c6-bench.py --compare --port /dev/cu.usbmodem14401
python scripts/run-c6-bench.py --file target/bench-c6-compare/capture.csv
```

The runner captures 36 reduced-RAM samples followed by 36 full samples. Each trial replays the same batch, software keys and public 32-byte ML-DSA randomizer in both modes. Byte `i` of the randomizer equals the zero-based trial number plus `i`. **Use these predictable inputs only with the public test keys.** The ordinary C6 benchmark still calls `esp_fill_random`.

The firmware verifies each signature and compares the SHA-256 digests of each pair's encoded evidence outside the timers. A mismatch fails the round. The runner checks trial order, batch sizes and evidence lengths before saving. For each phase it reports the median of the 36 individual reduced/full time ratios. A value above 1 means the full implementation was faster. Comparing the randomized baseline against a separate run would mix the memory tradeoff with differences in rejection sampling.

In the original QEMU comparison, the RV32 stack watermark rose from 39,592 B with reduced RAM to 91,800 B with the full implementation, an increase of 52,208 B. That comparison image reserved 128 KiB for the task and occupied 249,200 B as a RAM binary. It includes both implementations and the evidence checks. Keep the 64 KiB baseline image for measuring the standalone reduced-RAM path. FreeRTOS reports a cumulative stack watermark for the task's lifetime. Capture the first round after upload to see the reduced phase before the full phase affects that watermark. Use `--compare --listen PORT` to reconnect if only timing data is needed.

`just bench-host` also compares the evidence byte for byte and checks all 72 samples with `HostVerifier`. On Apple Silicon, nine consecutive release runs gave a median paired hybrid signing speedup of 1.86× across runs (1.83–1.91×). Use the physical comparison for C6 latency decisions.

## Batch size tradeoff

Each sample uses the [same test enrollment](../tests/fixtures/device.cbor), a fixed payload and URI, sequences starting at 1 and ten simulated readings per second. Nine runs per count include randomized ML-DSA signing. The table shows one **Apple Silicon host run** in release mode. Host timings cannot predict board latency.

| Readings | Build µs | Sign µs | Verify µs | Evidence B | Journal B | Upload B | B/reading | One proof B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 557 | 130 | 3,527 | 3,784 | 3,675 | 3,675.00 | 3,680 |
| 5 | 6 | 403 | 129 | 3,527 | 4,596 | 4,267 | 853.40 | 3,730–3,830 |
| 64 | 79 | 495 | 127 | 3,528 | 16,615 | 13,041 | 203.77 | 3,981–3,983 |
| 256 | 315 | 446 | 127 | 3,529 | 55,785 | 41,651 | 162.70 | 4,082–4,085 |

- Build covers sample hashing, Merkle accumulation and flush. Sign includes authorization and both signatures. Verify covers trust checks and both signatures. Key generation, random input acquisition, evidence encoding, journal I/O and selective proofs are outside those timers. ML-DSA rejection sampling introduces timing variation.
- Upload sums the canonical leaves plus one canonical evidence array. This byte budget excludes the original payloads, URI strings, transport framing and any Base transaction. The journal includes record framing, key metadata, sealed evidence and acknowledgement. Retain the leaves to generate future disclosures.
- The verifier checks a proof at every index. A self-contained proof repeats the signatures. A five-reading proof for index 4 is smaller than one for index 2 because its Merkle path is shorter.
- At 1 Hz with the default 60-second deadline, start by closing around 60 readings. Larger batches require a faster sample rate or a longer deadline. A 256-reading batch saves another 41 bytes per reading over 64 at the cost of more retention and delay.

## Key handling and release gates

The [benchmark](../benchmarks/) uses the SDK portable provider and the mldsa-native C sources bundled with the locked aws-lc-sys dependency. By default it selects serial SHAKE and reduced-RAM arithmetic, uses tiny-keccak for SHAKE and ed25519-dalek for the software baseline. The host checks both signatures through `HostVerifier`. The two ML-DSA paths share upstream code. Keep the separate OpenSSL interoperability test. This benchmark configuration is unaudited and intended only for public fixtures. The board uses `esp_fill_random` with the radio off for test variability. Production entropy must be evaluated separately.

The [SE050 adapter](../crates/vertices-crypto/src/se050.rs) implements raw EdDSASign for an already provisioned object using [NXP AN12413](https://www.nxp.com/docs/en/application-note/AN12413.pdf), sections 4.10.1.2 and 7.1. Check the [part configuration](https://www.nxp.com/docs/en/application-note/AN12436.pdf) for Ed25519 support. The adapter sends the exact header and reverses the two raw signature components separately. A middleware layer that already normalizes signatures must skip this conversion.

The host exercises that adapter with a simulated applet and real portable ML-DSA. A physical port must implement the selected applet session, secure messaging, authenticated provisioning and T=1 transport. Check the maximum header length, byte order, pin binding, access policy and rejection of an unauthorized host on the actual device. The board baseline uses software Ed25519. The test setup never provisions a secure element.

Even with SE050-backed Ed25519, MCU software can access the ML-DSA seed, expanded secret key and intermediate buffers. A compromised MCU may also invoke an authorized Ed25519 signing session. Evaluate isolated ML-DSA separately. Require on-chip generation, a demonstrably non-exportable key, signing the full canonical message with the correct context, a usable host API and measured throughput.

Before a production decision, repeat measurements with the intended radio and storage enabled, test restart and rollback recovery, verify secure boot and signed updates, and obtain an independent protocol and implementation review. Hybrid TLS and chain settlement require separate validation. A valid signature authenticates a device statement and cannot establish sensor accuracy.
