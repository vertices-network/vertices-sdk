#include <stdint.h>
#include <stdio.h>
#include "esp_err.h"
#include "esp_heap_caps.h"
#include "esp_random.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

extern int vertices_benchmark(void);

uint64_t bench_now_us(void) { return esp_timer_get_time(); }
#ifdef BENCH_COMPARE
_Static_assert(CONFIG_ESP_MAIN_TASK_STACK_SIZE >= 131072, "Rebuild with sdkconfig.compare");
#define ROUND_SUFFIX ",compare"
void bench_pair(uint32_t full, uint32_t trial, uint32_t n, uint32_t build,
                uint32_t sign, uint32_t verify, uint32_t size) {
    printf("sample,%s,%u,%u,%u,%u,%u,%u,%u\n", full ? "full" : "reduced",
           (unsigned)trial, (unsigned)n, (unsigned)build, (unsigned)sign,
           (unsigned)verify, (unsigned)size, (unsigned)uxTaskGetStackHighWaterMark(NULL));
    vTaskDelay(1);
}
#else
#define ROUND_SUFFIX ""
void bench_random(uint8_t *bytes) { esp_fill_random(bytes, 32); }

void bench_report(uint32_t n, uint32_t build, uint32_t sign, uint32_t verify, uint32_t size) {
    printf("sample,%u,%u,%u,%u,%u\n", (unsigned)n, (unsigned)build,
           (unsigned)sign, (unsigned)verify, (unsigned)size);
    vTaskDelay(1);
}

#endif

void app_main(void) {
    // Repeat so a monitor attached after a RAM download can capture a full run.
    while (1) {
        printf("start,%u,%u" ROUND_SUFFIX "\n", CONFIG_ESP_DEFAULT_CPU_FREQ_MHZ, CONFIG_ESP_MAIN_TASK_STACK_SIZE);
        ESP_ERROR_CHECK(heap_caps_monitor_local_minimum_free_size_start());
        size_t before = heap_caps_get_free_size(MALLOC_CAP_8BIT);
        int rc = vertices_benchmark();
        size_t low = heap_caps_get_minimum_free_size(MALLOC_CAP_8BIT);
        ESP_ERROR_CHECK(heap_caps_monitor_local_minimum_free_size_stop());
        printf("done,%d,%u,%u,%u\n", rc, (unsigned)uxTaskGetStackHighWaterMark(NULL),
               (unsigned)before, (unsigned)low);
        fflush(stdout);
        vTaskDelay(pdMS_TO_TICKS(3000));
    }
}
