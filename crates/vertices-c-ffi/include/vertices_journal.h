#pragma once
#include "vertices_rust.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Optional Cargo feature "journal" or CMake VERTICES_JOURNAL=ON.
 * All storage is caller-owned. Never copy, serialize or share a live handle.
 * Initialize with open before use. After a storage error reopen with the
 * original checkpoint. Never reset a missing checkpoint automatically. */
#define VERTICES_JOURNAL_SLOT_BYTES 256
#define VERTICES_JOURNAL_DATA_BYTES 188
#define VERTICES_JOURNAL_CURSOR_BYTES 84
#define VERTICES_JOURNAL_EVIDENCE 256 /* storage key, separate from slots 0..255 */
#define VERTICES_JOURNAL_HEADER_BYTES 160

typedef struct { uint64_t opaque[640]; } vertices_journal_t;

/* A non-null slots buffer selects RAM (capacity * 256 writable bytes).
 * Otherwise supply read and write for opaque slots and the evidence key.
 * Return zero only after exact reads or completed writes, including sync
 * for durable storage. Do not disturb committed slots during a torn write.
 * Use separate regions for slots and evidence (up to 3541 bytes).
 *
 * RAM slots cannot recover a pending batch. Opening with a persistent
 * cursor that still references RAM returns CHECKPOINT_MISMATCH.
 * first > 0 selects session-only state. Set first = 0 and supply both cursor
 * callbacks for persistent state. Provision the initial cursor separately.
 * advance must atomically compare the previous 84 bytes and replace them
 * with the next 84. Reject stale or missing checkpoints.
 *
 * The SDK copies this configuration. Slots and context must outlive the
 * handle. Callbacks are synchronous, must not reenter the journal and must
 * never retain the provided buffers. */
typedef struct {
    uint8_t device_id[16];
    uint64_t first;
    uint64_t deadline_secs;
    uint16_t capacity;
    uint8_t *slots;
    void *context;
    int (*read)(void *, uint16_t key, uint8_t *out, size_t len);
    int (*write)(void *, uint16_t key, const uint8_t *bytes, size_t len);
    int (*load)(void *, uint8_t *cursor);
    int (*advance)(void *, const uint8_t *previous, const uint8_t *next);
} vertices_journal_config_t;

typedef struct {
    uint8_t device_id[16];
    uint32_t epoch;
    uint8_t key_set_id[48]; /* from the independently enrolled key pair */
} vertices_journal_keys_t;

typedef struct {
    vertices_journal_keys_t keys;
    uint64_t sequence, timestamp;
    uint16_t codec_id, codec_version, payload_len, uri_len;
    uint8_t data[VERTICES_JOURNAL_DATA_BYTES]; /* payload followed by URI */
} vertices_journal_sample_t;

typedef struct {
    uint64_t next_sequence; /* zero means exhausted */
    uint16_t count;
    const uint8_t *pending; /* borrowed until the next journal operation */
    size_t pending_len;     /* zero when no sealed batch is pending */
    uint8_t digest[48];     /* SHA-384 of the pending bytes */
} vertices_journal_info_t;

/* Inputs must be initialized and disjoint from writable outputs and handle.
 * Check every status before using outputs. A failed open invalidates the handle. */
vertices_status_t vertices_journal_initial_cursor(const uint8_t device_id[16],
    uint64_t first, uint8_t out[VERTICES_JOURNAL_CURSOR_BYTES]);
vertices_status_t vertices_journal_open(vertices_journal_t *, const vertices_journal_config_t *);
vertices_status_t vertices_journal_info(vertices_journal_t *, vertices_journal_info_t *);
vertices_status_t vertices_journal_append(vertices_journal_t *, const vertices_journal_sample_t *,
    uint64_t monotonic_secs, uint8_t *flush_required);
vertices_status_t vertices_journal_read(vertices_journal_t *, uint16_t index, vertices_journal_sample_t *);
/* Non-null active checks the deadline and key rotation (len = 0 if not due).
 * NULL forces a flush. Sign exactly the returned canonical header bytes. */
vertices_status_t vertices_journal_header(vertices_journal_t *, uint64_t monotonic_secs,
    const vertices_journal_keys_t *active, uint8_t out[VERTICES_JOURNAL_HEADER_BYTES], size_t *len);
/* Pass verified evidence or a verified hybrid proof (e.g. vertices_batch_sign).
 * The journal checks binding to the frozen header, not signature validity. */
vertices_status_t vertices_journal_seal(vertices_journal_t *, const uint8_t *evidence, size_t len);
vertices_status_t vertices_journal_seal_proof(vertices_journal_t *, const uint8_t *proof, size_t len);
/* Only after authenticated confirmation of the exact digest from the receiver. */
vertices_status_t vertices_journal_acknowledge(vertices_journal_t *, const uint8_t digest[48]);

#ifdef __cplusplus
}
#endif
