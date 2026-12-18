# Vertices SDK engineering roadmap

The next field test should answer a practical question. If a probe loses power halfway through an upload, can an independent receiver recover every acknowledged reading, detect a gap and count each reading only once?

## Current baseline

The [offline demo](docs/quickstart.md) signs a Merkle batch with Ed25519 and ML-DSA-65. Rust and C callers can produce selective proofs. The verifier checks the original bytes with independently enrolled keys. The [journal](docs/batch.md#power-loss-on-nor-flash) and POSIX demo exercise restart and retry behavior.

The [ESP32-C6 demo](docs/embedded.md#esp32-c6-pico-live-demo) signs synthetic batches using public fixture keys. Its visualization queue is volatile and the sequence resets on boot. A real sensor, protected credentials, durable delivery and an independent archive are still needed.

The [host receiver](docs/publication.md#when-can-the-device-delete-a-batch) archives verified batches and signs Ed25519 receipts. The POSIX process test drops a receipt and restarts both sides. The read-only Zenoh viewer does not acknowledge delivery.

The [USB delivery fixture](docs/embedded.md#recover-a-batch-over-usb) and [onboard NOR reset test](docs/embedded.md#recover-from-onboard-nor) passed on an ESP32-C6-Pico on 18 December 2026. The board retried identical evidence, rejected a forged receipt and retained sequence 9 across another reboot. The next tests cover power loss during flash operations and protection against cursor rollback.

## Priorities

### P1 — Configurable storage and recovery

The [optional journal](docs/storage.md) supports disposable RAM sessions and application-supplied storage in Rust and C. Keep `vertices-core` independent of storage. For the physical recovery test, select persistent storage and a protected cursor. For streaming products, document the archive acknowledgement policy and the response to a lost pending range.

Keep SDK crates allocation-free on embedded targets. Put platform implementations
in this repository under `platforms/`, with a separate build for each board.
Dependencies point from applications and board support into the SDK. No HAL,
RTOS, Wi-Fi stack or board pin mapping belongs in the protocol or journal.
Keep the existing POSIX, Embassy and Zephyr benchmark paths.

- **PR 8 — Durable acquisition.** Share the batch lifecycle between the host and a
  bounded NOR journal. Commit the original payload, URI and sequence before
  reporting success. Freeze a partial batch on reboot, persist signed evidence
  before delivery and retry identical bytes until acknowledged. Inject cuts
  during erase, append, signing, seal, transmission and acknowledgement. Start
  with the POSIX test node and a local live view driven by real signed fixtures.
- **PR 9 — Receiver and live telemetry.** Connect the view to a transport-neutral
  receiver. Verify each disclosure against pinned keys, persist receiver state,
  suppress duplicates, flag gaps and authenticate acknowledgements. Stream live
  readings into an auto-following log with a pause control, heartbeat age,
  online/offline transitions, batch progress, Merkle paths, root and both
  signatures. Distinguish provisional readings from verified evidence. A live
  heartbeat does not establish reading authenticity. Use the Vertices SDK
  website styling. Keep a read-only direct Zenoh mode alongside POSIX fault
  injection. The local subscriber connects to one publisher without a router
  and verifies batches against an independent enrollment. Keep durable delivery
  and authenticated ACKs separate from the dashboard.
- **PR 10 — First physical node.** Prefer Embassy Rust on the ESP32-C6-Pico in
  `platforms/embassy/esp32-c6-pico/`. Connect a real sensor, provisioned keys,
  a reserved flash partition, a trusted checkpoint and Wi-Fi. Wire the
  `platforms/zenoh` Rust `zenoh-nostd` publisher to the Embassy network stack.
  Boot without USB, synchronize time via SNTP and keep signing without a viewer.
  Discover the node on the LAN or specify its IP and verify against local
  enrollment. Test late join, unplug,
  reconnect and invalid signatures. Verify the journal progresses without a
  dashboard and measure RAM during simultaneous radio and signing. Repeat the failure
  matrix on hardware and measure RAM, flash wear, latency, throughput and energy
  per reading under radio load. Retain Zephyr as a second RTOS integration.

**Success gate** — Interrupt a node while collecting and uploading. After restart
an independent receiver verifies each recovered reading, accepts each sequence
only once and highlights gaps. An invalid or missing checkpoint stops the node.
Publish measurements with the board, firmware and workload identified.

### P1 — Retrieve evidence while a device is offline

Use the [storage and publication design](docs/publication.md) to build a reference archive. Stream records while the device maintains its Merkle accumulator. Bind each durable acknowledgement to the intended record and keep unsigned records pending until the signed batch arrives. Save the original payloads, URI bytes, ordered leaves and exact signed evidence.

Request a reading by device ID and sequence after disconnecting the device. Have an independent verifier check both signatures and the inclusion proof. Repeat after losing a replica, replaying an upload and corrupting one stored byte. Measure the device retry buffer, storage per batch and retrieval time.

### P2 — Protect device keys

Evaluate [hardware signing](docs/secure-hardware.md) on a physical board. Document which secrets the MCU can access, how signing requests are authorized and how to replace a compromised key. Test each provider against the same signed header format. A production candidate must meet the chosen threat model and pass an independent review.

### P3 — Bind identity to firmware

Check authenticated boot measurements against an approved firmware policy. Test update and rollback, debug state and stale attestations. Keep the hardware attestation key separate from observation keys. If new fields are required, introduce an explicit version and preserve existing signed bytes. Use fresh verifier challenges for current device state and durable counters for stream continuity.

### P4 — Manage the fleet

Separate the manufacturer, operator, firmware signer and device credentials. Test factory provisioning, ownership transfer, rotation, recovery and retirement. Apply [enrollment and revocation policy](docs/security.md) so authorized historical evidence survives normal rotation and compromised credentials are rejected.

### P5 — Validate a partner workflow

Work with a device manufacturer and a data consumer. For example, an energy operator could retrieve one signed reading to resolve a billing dispute. Measure integration effort, verification latency and the effect of missing or conflicting evidence. Document which decisions still require independent calibration, time or physical inspection.
