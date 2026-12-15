# Platform boundary

The crates under `crates/` expose protocol, signing and persistence interfaces.
Put application wiring, runtime tasks, clock and entropy sources, storage drivers
and board configuration under `platforms/`. Keep dependency direction one-way.
A board-specific build must not change the workspace's default Rust target,
linker, panic handler or feature selection for other platforms.

- [POSIX](posix/) runs a synthetic 1 Hz temperature node against a file-backed
  NOR partition. The [live demo](../demos/live/) owns the process and receives
  verified readings. Run `just live` or `just live-test` from the SDK root.
- [Zenoh](zenoh/) contains the fixed-buffer publisher, Embassy TCP adapter,
  native subscriber and loopback publisher example. Its standalone manifest
  keeps transport dependencies out of the SDK workspace. See the
  [direct link walkthrough](../docs/quickstart.md#connect-to-a-zenoh-publisher).
- The planned first hardware port is Embassy on the ESP32-C6-Pico. Isolate
  the HAL, partitions, time driver, sensor and radio under
  `platforms/embassy/esp32-c6-pico/` with their own build configuration.
  Provide exclusive flash access and a separately protected cursor. Run
  synchronous signing and flash operations outside latency-sensitive tasks.
- The [Zephyr benchmark](../benchmarks/zephyr/) exercises the C interface.
  A Zephyr sensor application will own the RTOS and board integration.

The [platform guide](../docs/embedded.md) distinguishes host, emulator and
hardware results. A cross-compile does not exercise flash on a board.
