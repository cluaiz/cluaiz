| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 16384 | pp512 | 276.87 ± 0.97 |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 16384 | pp2048 | 284.98 ± 3.23 |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 16384 | tg128 | 67.88 ± 0.02 |
