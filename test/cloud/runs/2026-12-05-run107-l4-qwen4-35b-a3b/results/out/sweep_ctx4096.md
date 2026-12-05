| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 4096 | pp512 | 1601.73 ± 1094.55 |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 4096 | tg128 | 67.63 ± 0.13 |
