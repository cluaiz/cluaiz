| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 16384 | pp8192 | 437.29 ± 0.00 |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 16384 | tg128 | 67.39 ± 0.00 |
