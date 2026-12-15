# Benchmark explorer

Compare two memory configurations using the same 36 pairs of measurements from an ESP32-C6-Pico at 160 MHz. Choose a batch size to see the median time per phase across nine matched trials.

## Compare memory modes

## Interpret the results

The signing speedup is the median of the nine paired ratios. Total time is the median of per-trial sums. Each phase has its own median, so adding the displayed phase values may give a different result.

The stack watermark covers the full phase across all batch sizes. The full phase ran second on the same stack. The readings exclude radio, TLS, a persistent MCU journal and external key transport. Allow margin for your firmware and measure on your own target.

## Reproduce the comparison

```sh
python3 scripts/bench-report.py --file benchmarks/results/esp32-c6-pico-160mhz-compare.csv
```

Inspect the [raw capture](../benchmarks/results/esp32-c6-pico-160mhz-compare.csv) or [run on another platform](embedded.md#run-the-benchmarks). This historical board run uses fixed test randomness to compare modes. See the [randomized baseline](embedded.md#randomized-reduced-ram-baseline) for a separate experiment.
