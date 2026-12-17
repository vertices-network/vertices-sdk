/* Compile against the public header and link the no-crypto journal feature. */
#include "vertices_journal.h"
#include <assert.h>
#include <string.h>

static struct {
    uint8_t cursor[VERTICES_JOURNAL_CURSOR_BYTES];
    uint8_t slot[VERTICES_JOURNAL_SLOT_BYTES];
    int fail;
} store;

static int load(void *ctx, uint8_t *out) {
    assert(ctx == &store);
    memcpy(out, store.cursor, sizeof store.cursor);
    return 0;
}
static int advance(void *ctx, const uint8_t *old, const uint8_t *next) {
    assert(ctx == &store && memcmp(old, store.cursor, sizeof store.cursor) == 0);
    if (store.fail) return -1;
    memcpy(store.cursor, next, sizeof store.cursor);
    return 0;
}
static int read_slot(void *ctx, uint16_t key, uint8_t *out, size_t len) {
    assert(ctx == &store && key == 0 && len == sizeof store.slot);
    memcpy(out, store.slot, len);
    return 0;
}
static int write_slot(void *ctx, uint16_t key, const uint8_t *bytes, size_t len) {
    assert(ctx == &store && key == 0 && len == sizeof store.slot);
    memcpy(store.slot, bytes, len);
    return 0;
}

int main(void) {
    static vertices_journal_t journal;
    uint8_t slots[2 * VERTICES_JOURNAL_SLOT_BYTES];
    vertices_journal_config_t cfg = {
        .device_id = {1}, .first = 7, .deadline_secs = 60,
        .capacity = 2, .slots = slots
    };
    vertices_journal_sample_t sample = {
        .keys = {.device_id = {1}, .epoch = 1, .key_set_id = {2}},
        .sequence = 7, .timestamp = 123, .codec_id = 1, .codec_version = 1,
        .payload_len = 2, .data = {'2', '1'}
    };
    vertices_journal_sample_t recovered;
    vertices_journal_info_t info;
    uint8_t header[VERTICES_JOURNAL_HEADER_BYTES], flush;
    size_t len;
    assert(vertices_journal_open(&journal, &cfg) == VERTICES_STATUS_OK);
    assert(vertices_journal_append(&journal, &sample, 0, &flush) == VERTICES_STATUS_OK && !flush);
    assert(vertices_journal_info(&journal, &info) == VERTICES_STATUS_OK);
    assert(info.count == 1 && info.next_sequence == 8 && info.pending_len == 0 && !info.pending);
    assert(vertices_journal_header(&journal, 59, &sample.keys, header, &len) == VERTICES_STATUS_OK && !len);
    assert(vertices_journal_header(&journal, 60, &sample.keys, header, &len) == VERTICES_STATUS_OK && len);
    assert(vertices_journal_open(&journal, &cfg) == VERTICES_STATUS_OK);
    assert(vertices_journal_info(&journal, &info) == VERTICES_STATUS_OK && info.count == 0);

    cfg.first = 0;
    assert(vertices_journal_open(&journal, &cfg) == VERTICES_STATUS_INVALID_ARGUMENT);
    assert(vertices_journal_info(&journal, &info) == VERTICES_STATUS_INVALID_STATE);
    cfg.load = load;
    cfg.advance = advance;
    cfg.context = &store;
    cfg.slots = NULL;
    cfg.read = read_slot;
    cfg.write = write_slot;
    cfg.capacity = 1;
    assert(vertices_journal_initial_cursor(cfg.device_id, 7, store.cursor) == VERTICES_STATUS_OK);
    assert(vertices_journal_open(&journal, &cfg) == VERTICES_STATUS_OK);
    store.fail = 1;
    assert(vertices_journal_append(&journal, &sample, 0, &flush) == VERTICES_STATUS_STORAGE_ERROR);
    assert(vertices_journal_info(&journal, &info) == VERTICES_STATUS_INVALID_STATE);
    store.fail = 0;
    assert(vertices_journal_open(&journal, &cfg) == VERTICES_STATUS_OK);
    assert(vertices_journal_info(&journal, &info) == VERTICES_STATUS_OK && !info.count);
    assert(vertices_journal_append(&journal, &sample, 0, &flush) == VERTICES_STATUS_OK && flush);
    assert(vertices_journal_open(&journal, &cfg) == VERTICES_STATUS_OK);
    assert(vertices_journal_read(&journal, 0, &recovered) == VERTICES_STATUS_OK);
    assert(recovered.sequence == 7 && recovered.payload_len == 2 && !memcmp(recovered.data, "21", 2));
    cfg.slots = slots;
    cfg.read = NULL;
    cfg.write = NULL;
    assert(vertices_journal_open(&journal, &cfg) == VERTICES_STATUS_CHECKPOINT_MISMATCH);
    return 0;
}
