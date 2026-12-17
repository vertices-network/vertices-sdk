#pragma once

#include <stddef.h>
#include <stdint.h>

#define VERTICES_DEVICE_ID_LEN 16
#define VERTICES_SIGNATURE_LEN 64
#define VERTICES_CONTENT_HASH_LEN 32
#define VERTICES_MAX_SIGNING_BYTES 154
#define VERTICES_MAX_ENVELOPE_BYTES 393

typedef struct {
    uint8_t device_id[VERTICES_DEVICE_ID_LEN];
    uint64_t sequence;
    uint64_t timestamp;
    const uint8_t *payload;
    size_t payload_len;
    uint16_t payload_codec_id;
    uint16_t payload_codec_version;
    const uint8_t *metadata_uri;
    size_t metadata_uri_len;
    uint8_t signature[VERTICES_SIGNATURE_LEN];
} vertices_observation_input_t;

typedef enum {
    VERTICES_STATUS_OK = 0,
    VERTICES_STATUS_INVALID_ARGUMENT = 1,
    VERTICES_STATUS_BUFFER_TOO_SMALL = 2,
    VERTICES_STATUS_INVALID_OBSERVATION = 3,
    VERTICES_STATUS_SIGNING_FAILED = 4,
    VERTICES_STATUS_VERIFICATION_FAILED = 5,
    VERTICES_STATUS_STORAGE_ERROR = 6,
    VERTICES_STATUS_CHECKPOINT_MISMATCH = 7,
    VERTICES_STATUS_INVALID_STATE = 8,
} vertices_status_t;

vertices_status_t vertices_observation_encode(
    const vertices_observation_input_t *input,
    uint8_t *signing_output, size_t signing_capacity, size_t *signing_len,
    uint8_t *envelope_output, size_t envelope_capacity, size_t *envelope_len,
    uint8_t *content_hash_output);
