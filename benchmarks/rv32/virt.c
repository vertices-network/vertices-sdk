// QEMU virt execution check, not a timing or peripheral simulation.
#include <stdint.h>
extern int vertices_benchmark(void);
extern volatile uint32_t bottom[], top[];

__asm__(".section .entry,\"ax\"\n"
        ".global _start\n"
        "_start: la sp, top\n"
        "la t0, bottom\n"
        "li t1, 0xa5a5a5a5\n"
        "1: sw t1, 0(t0)\n"
        "addi t0, t0, 4\n"
        "bne t0, sp, 1b\n"
        "tail run_fixture\n"
        ".text\n");

static unsigned samples;
static int failed;
uint64_t bench_now_us(void) { return 0; }

// Reproducible, public rejection-sampling fixtures for the emulator only.
void bench_random(uint8_t *bytes) {
    for (unsigned i = 0; i < 32; ++i) bytes[i] = (uint8_t)(samples + i);
}

void bench_report(uint32_t n, uint32_t build, uint32_t sign, uint32_t verify, uint32_t size) {
    static const unsigned counts[] = {1, 5, 64, 256};
    static const unsigned sizes[] = {3527, 3527, 3528, 3529};
    unsigned group = (samples++ % 36) / 9;
    if (group >= 4 || n != counts[group] || size != sizes[group]) failed = 1;
}

static void uart(char c) { *(volatile uint8_t *)0x10000000 = c; }

static void watermark(void) {
    volatile uint32_t *p = bottom;
    while (p < top && *p == 0xa5a5a5a5) ++p;
    unsigned used = (uintptr_t)top - (uintptr_t)p;
    for (const char *s = "RV32 stack watermark (bytes): "; *s; ++s) uart(*s);
    if (used >= 100000) uart('0' + used / 100000);
    for (unsigned d = 10000; d; d /= 10) uart('0' + used / d % 10);
    uart('\n');
    if (p == bottom) failed = 1;
}

#ifdef BENCH_COMPARE
#define EXPECTED 72
void bench_pair(uint32_t full, uint32_t trial, uint32_t n, uint32_t build,
                uint32_t sign, uint32_t verify, uint32_t size) {
    if (full != samples / 36 || trial != samples % 36) failed = 1;
    bench_report(n, build, sign, verify, size);
    if (samples == 36) watermark();
}
#else
#define EXPECTED 36
#endif

void run_fixture(void) {
    int result = vertices_benchmark();
    watermark();
    // QEMU virt SiFive test finisher.
    *(volatile uint32_t *)0x100000 = (failed || result || samples != EXPECTED) ? 0x13333 : 0x5555;
    for (;;) {}
}
