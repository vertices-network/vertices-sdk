# Choose storage and recovery

The smallest Vertices integration needs **no filesystem, flash partition, RTOS, network stack or heap**. Use `vertices-core` to build a batch. Add `vertices-storage` only if you want the SDK to retain readings, manage retries or recover after a reset.

## What must survive a reset?

- **Nothing** Use `RamJournal<N>` for one disposable session. It retains up to N readings and the exact signed evidence until acknowledgement. A reboot loses both, including the sequence position. Start a new session only with an authorized starting sequence.
- **Sequence only** Pair `RamStorage<N>` with your own persistent `CursorStore`. After a confirmed batch, reopening resumes at the next sequence. If power fails with a pending batch, opening returns `CheckpointMismatch`. Resolve the missing data with the receiver before continuing.
- **Every committed reading** Use `FlashJournal` with a dedicated NOR partition and independent trusted cursor, or implement a durable backend. Reopening freezes the committed prefix or recovers the original sealed bytes for retry.
- **Records stored elsewhere** Stream readings to an archive and keep only the [Merkle accumulator](accumulator.md) on the device. Your application handles delivery, acknowledgements and recovery of pending state. The accumulator alone cannot restore a batch after reset.

## Start with RAM

In a bare-metal Rust application, depend on `vertices-core` and add `vertices-storage` with `default-features = false` to disable the host filesystem journal. This example collects one reading and freezes the header. The device ID and key set below are test values. In production, take the keys from the provisioned enrollment.

```rust
use vertices_core::{PayloadCodec, batch::{Keys, Leaf}};
use vertices_storage::RamJournal;

let device = [1; 16];
let keys = Keys { device_id: device, epoch: 1, key_set_id: [2; 48] };
let mut journal = RamJournal::<8>::new(device, 1, 60)?;
let payload = b"21.5";
let codec = PayloadCodec { id: 1, version: 1 };
let leaf = Leaf::new(device, 1, 123, payload, codec, b"")?;
journal.append(&leaf, keys, 0, payload, b"")?;
let header = journal.flush()?;
```

The first sequence is 1 and the deadline is 60 monotonic seconds. For continuous collection use `next_sequence()`, stop when it returns `None`, flush when `append` returns true and call `poll` on timer ticks or key changes.

Each slot holds **188 bytes of payload and URI combined**. Eight slots take 2,048 bytes. Budget separately for the journal's 3,541-byte evidence buffer, batch state, cursor, stack and signing workspace. The 434-byte accumulator alone is enough to compute a root if you retain the original records elsewhere.

## Separate readings from security state

The SDK controls the order of writes. Your application chooses the medium and supplies the guarantees that make those writes reliable.

| Interface | Responsibility |
| --- | --- |
| [BatchStorage](../crates/vertices-storage/src/journal.rs) | Store 1–256 opaque 256-byte slots and the sealed evidence. Never damage a committed slot when writing another. A durable backend must sync writes before returning success. |
| [CursorStore](../crates/vertices-storage/src/journal.rs) | Load the checkpoint and atomically compare and advance it. Protect it against rollback. A missing checkpoint on an enrolled device is an error. |
| `BatchJournal` | Check sequence and key continuity, bind evidence to a frozen header, retry identical bytes and retire only the acknowledged batch. |

Use `BatchJournal::with_storage(backend, cursor_store, device, 60)` for a custom medium such as FRAM. Set `can_reopen()` to false for volatile slots. See the [custom backend tests](../crates/vertices-storage/tests/storage.rs) and [NOR power-cut guide](batch.md#power-loss-on-nor-flash).

Provision `Cursor::initial(device, first)` once. The 84-byte cursor encoding carries the device, sequence position, count, evidence length, revision and digest. Encoding does not protect it from replacement. A persistent cursor advances on **each append, seal and acknowledgement**. Account for write endurance even if the payloads stay in RAM.

## Retry the same batch

1. [Sign and verify](hybrid.md#sign-and-verify) the frozen header, then pass the encoded evidence to `seal`. The journal checks header binding. Signature verification belongs to the signing layer.
2. Transmit the exact bytes from `pending_publication()`. Use `reading(index)` to retrieve retained data until the receiver confirms storage.
3. Pass the SHA-384 digest of those exact bytes to `acknowledge` only after authenticated confirmation. A lost acknowledgement can cause duplicate delivery. See [signed delivery receipts](publication.md#when-can-the-device-delete-a-batch). The receiver needs [replay protection](replay.md).
4. After an ambiguous write failure, reopen using the original storage and cursor. Never skip a missing range automatically. The current ingestion policy rejects sequence gaps.

## Use the C adapter

Enable the optional `journal` Cargo feature on `vertices-c-ffi` or set `VERTICES_JOURNAL=ON` in CMake. The journal works without a software signing provider. Existing callers of `vertices_batch_sign` can continue to manage their own buffers without a journal.

```c
#include "vertices_journal.h"

static vertices_journal_t journal;
static uint8_t slots[8 * VERTICES_JOURNAL_SLOT_BYTES];

vertices_status_t start_session(void) {
    vertices_journal_config_t config = {
        .device_id = {1}, .first = 1, .deadline_secs = 60,
        .capacity = 8, .slots = slots
    };
    return vertices_journal_open(&journal, &config);
}
```

The caller supplies the 5,120-byte opaque handle and slot memory. For persistent storage, supply read and write callbacks instead of slots. Use `first = 0` with both checkpoint callbacks to load an existing cursor. A positive `first` explicitly starts volatile sequence state.

See the [C header](../crates/vertices-c-ffi/include/vertices_journal.h) and [working C example](../tests/journal.c). Run `just test recovery` for the C example, RAM and custom storage checks, simulated power cuts and bare-metal builds. Run `just test portable` for the [hybrid signing path](embedded.md#sign-a-batch-from-c).
