#pragma once
#include <stddef.h>
#include <stdint.h>

#define SHAKE128_RATE 168
#define SHAKE256_RATE 136

// Opaque storage for tiny_keccak::Shake. Rust checks size and alignment.
typedef struct { uint64_t words[32]; } mld_shake128ctx;
typedef mld_shake128ctx mld_shake256ctx;

void bench_xof_init(mld_shake128ctx *ctx, int bits);
void bench_xof_absorb(mld_shake128ctx *ctx, const uint8_t *input, size_t len);
void bench_xof_squeeze(uint8_t *out, size_t len, mld_shake128ctx *ctx);
#define mld_shake128_init(c) bench_xof_init(c, 128)
#define mld_shake256_init(c) bench_xof_init(c, 256)
#define mld_shake128_absorb bench_xof_absorb
#define mld_shake256_absorb bench_xof_absorb
#define mld_shake128_squeeze bench_xof_squeeze
#define mld_shake256_squeeze bench_xof_squeeze
// tiny-keccak finalizes on first squeeze.
#define mld_shake128_finalize(c) ((void)(c))
#define mld_shake256_finalize(c) ((void)(c))
#define mld_shake128_release(c) ((void)(c))
#define mld_shake256_release(c) ((void)(c))

static inline void mld_shake256(uint8_t *out, size_t len, const uint8_t *in, size_t n) {
    mld_shake256ctx ctx;
    mld_shake256_init(&ctx);
    mld_shake256_absorb(&ctx, in, n);
    mld_shake256_squeeze(out, len, &ctx);
}
