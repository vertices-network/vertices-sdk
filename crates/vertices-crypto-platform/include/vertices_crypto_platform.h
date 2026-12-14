#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define VERTICES_CRYPTO_EVM_ADDRESS_LEN 20
#define VERTICES_CRYPTO_EVM_SIGNATURE_LEN 65
#define VERTICES_CRYPTO_ED25519_PUBLIC_KEY_LEN 32
#define VERTICES_CRYPTO_ED25519_SIGNATURE_LEN 64

/* Opaque provider-owned key identifier. It need not be a string. */
typedef struct {
    const uint8_t *bytes;
    size_t len;
} vertices_crypto_key_ref_t;

/*
 * Callbacks return zero on success. Public keys are uncompressed X || Y
 * coordinates (64 bytes); signatures are canonical r || s || y_parity
 * (65 bytes).
 */
typedef int (*vertices_crypto_public_key_fn)(
    void *context, vertices_crypto_key_ref_t key,
    uint8_t public_key_output[64]);
typedef int (*vertices_crypto_sign_digest_fn)(
    void *context, vertices_crypto_key_ref_t key,
    const uint8_t digest[32],
    uint8_t signature_output[VERTICES_CRYPTO_EVM_SIGNATURE_LEN]);

typedef struct {
    void *context;
    vertices_crypto_public_key_fn public_key;
    vertices_crypto_sign_digest_fn sign_digest;
} vertices_crypto_provider_t;

typedef int (*vertices_crypto_ed25519_public_key_fn)(
    void *context, vertices_crypto_key_ref_t key,
    uint8_t public_key_output[VERTICES_CRYPTO_ED25519_PUBLIC_KEY_LEN]);
typedef int (*vertices_crypto_ed25519_sign_fn)(
    void *context, vertices_crypto_key_ref_t key,
    const uint8_t *message, size_t message_len,
    uint8_t signature_output[VERTICES_CRYPTO_ED25519_SIGNATURE_LEN]);
typedef struct {
    void *context;
    vertices_crypto_ed25519_public_key_fn public_key;
    vertices_crypto_ed25519_sign_fn sign;
} vertices_crypto_ed25519_provider_t;

typedef enum {
    VERTICES_CRYPTO_STATUS_OK = 0,
    VERTICES_CRYPTO_STATUS_INVALID_ARGUMENT = 1,
    VERTICES_CRYPTO_STATUS_SIGNING_FAILED = 4,
} vertices_crypto_status_t;

vertices_crypto_status_t vertices_crypto_evm_address(
    const vertices_crypto_provider_t *provider,
    vertices_crypto_key_ref_t key,
    uint8_t address_output[VERTICES_CRYPTO_EVM_ADDRESS_LEN]);

vertices_crypto_status_t vertices_crypto_evm_sign_digest(
    const vertices_crypto_provider_t *provider,
    vertices_crypto_key_ref_t key,
    const uint8_t digest[32],
    uint8_t signature_output[VERTICES_CRYPTO_EVM_SIGNATURE_LEN]);

vertices_crypto_status_t vertices_crypto_ed25519_public_key(
    const vertices_crypto_ed25519_provider_t *provider,
    vertices_crypto_key_ref_t key,
    uint8_t public_key_output[VERTICES_CRYPTO_ED25519_PUBLIC_KEY_LEN]);

vertices_crypto_status_t vertices_crypto_ed25519_sign(
    const vertices_crypto_ed25519_provider_t *provider,
    vertices_crypto_key_ref_t key,
    const uint8_t *message, size_t message_len,
    uint8_t signature_output[VERTICES_CRYPTO_ED25519_SIGNATURE_LEN]);

#ifdef __cplusplus
}
#endif
