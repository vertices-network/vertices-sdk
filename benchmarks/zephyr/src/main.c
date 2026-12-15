#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

extern int vertices_benchmark(void);

/* Extend the 32-bit cycle clock. A single measured step must fit one wrap. */
uint64_t bench_now_us(void)
{
    static uint32_t previous;
    static uint64_t cycles;
    uint32_t now = k_cycle_get_32();

    cycles += (uint32_t)(now - previous);
    previous = now;
    return k_cyc_to_us_floor64(cycles);
}

static unsigned stack_free(void)
{
    size_t unused;

    if (k_thread_stack_space_get(k_current_get(), &unused) != 0) {
        return 0;
    }
    return (unsigned)unused;
}

void bench_pair(uint32_t full, uint32_t trial, uint32_t n, uint32_t build,
                uint32_t sign, uint32_t verify, uint32_t size)
{
    printk("sample,%s,%u,%u,%u,%u,%u,%u,%u\n", full ? "full" : "reduced",
           (unsigned)trial, (unsigned)n, (unsigned)build, (unsigned)sign,
           (unsigned)verify, (unsigned)size, stack_free());
    k_yield();
}

int main(void)
{
    printk("start,zephyr,%u,compare\n", (unsigned)CONFIG_MAIN_STACK_SIZE);
    int status = vertices_benchmark();

    printk("done,%d,%u,-,-\n", status, stack_free());
    return status;
}
