# Platform boundary

The crates under `crates/` expose protocol, signing and persistence interfaces.
Put application wiring, runtime tasks, clock and entropy sources, storage drivers
and board configuration under `platforms/`. Keep dependency direction one-way.
A board-specific build must not change the workspace's default Rust target,
linker, panic handler or feature selection for other platforms.

- [POSIX](posix/) runs a synthetic 1 Hz temperature node against a file-backed
  NOR partition. The [live demo](../demos/live/) owns the process and receives
  verified readings. Run `just live` or `just test live` from the SDK root.
- [Zenoh](zenoh/) contains the fixed-buffer publisher, Embassy TCP adapter,
  native subscriber and loopback publisher example. Its standalone manifest
  keeps transport dependencies out of the SDK workspace. See the
  [direct link walkthrough](../docs/quickstart.md#connect-to-a-zenoh-publisher).
- [Embassy on the ESP32-C6-Pico](embassy/esp32-c6-pico/) runs a synthetic
  temperature source with reduced-RAM signing and a direct Zenoh listener.
  The board owns SNTP bootstrap and LAN discovery. Sampling runs without a viewer.
  See the [build and flash steps](../docs/embedded.md#esp32-c6-pico-live-demo).
  The [USB fixture](../docs/embedded.md#recover-a-batch-over-usb) tests delivery with host-backed storage.
  The [onboard NOR fixture](../docs/embedded.md#recover-from-onboard-nor)
  tests a lost receipt across a reset or power cut with a separate flash checkpoint.
  A real sensor and a rollback-resistant cursor are still pending.
- The [Zephyr benchmark](../benchmarks/zephyr/) exercises the C interface.
  A Zephyr sensor application will own the RTOS and board integration.

The [platform guide](../docs/embedded.md) distinguishes host, emulator and
hardware results. A cross-compile does not exercise flash on a board.
