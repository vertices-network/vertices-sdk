#pragma once
#include "vertices_rust.h"

#ifdef __cplusplus
extern "C" {
#endif

#define VERTICES_BATCH_MAX_COUNT 256
#define VERTICES_MAX_PROOF_BYTES 4111
#define VERTICES_MAX_ENROLLMENT_BYTES 2062

typedef struct {
    uint64_t sequence;
    uint64_t timestamp;      /* UTC seconds */
    uint64_t elapsed;        /* monotonic seconds since collection began */
    const uint8_t *payload;
    size_t payload_len;
    const uint8_t *uri;
    size_t uri_len;
} vertices_reading_t;

typedef struct {
    uint8_t device_id[VERTICES_DEVICE_ID_LEN];
    uint32_t epoch;
    uint16_t codec_id;
    uint16_t codec_version;
    uint8_t ed_public[32];
    const uint8_t *pq_seed;  /* caller-owned 32-byte secret */
    void *context;
    /* Return zero only after completely filling the output. Sign the raw header. */
    int (*sign_ed)(void *context, const uint8_t *message, size_t len, uint8_t signature[64]);
    int (*random)(void *context, uint8_t bytes[32]);
} vertices_batch_signer_t;

typedef struct {
    size_t proof_len;
    size_t enrollment_len;
    uint8_t proof[VERTICES_MAX_PROOF_BYTES]; /* includes complete signed evidence */
    uint8_t enrollment[VERTICES_MAX_ENROLLMENT_BYTES]; /* public candidate, pin separately */
} vertices_batch_output_t;

/* Requires hybrid-reduced or hybrid-full. Sign 1..256 contiguous samples
 * collected within 60 seconds and disclose the zero-based selected reading.
 * All inputs must remain readable and unchanged through the callbacks. Output
 * must be exclusive, aligned, and disjoint from inputs. No pointers retained.
 * Both lengths are zero on failure. Provision a separate trusted host pin. */
vertices_status_t vertices_batch_sign(const vertices_batch_signer_t *signer,
                                      const vertices_reading_t *readings,
                                      size_t count, size_t selected,
                                      vertices_batch_output_t *output);

#ifdef __cplusplus
}
#endif
