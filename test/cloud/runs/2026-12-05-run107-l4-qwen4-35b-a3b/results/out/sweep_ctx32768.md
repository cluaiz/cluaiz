| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 32768 | pp512 | 2374.78 ± 11.26 |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 32768 | tg128 | 69.36 ± 0.16 |
