| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 32768 | pp16384 | 327.77 ± 0.00 |
| qwen4exp 35B.A3B IQ2_XXS - 2.0625 bpw | 21.78 GiB | 56.38 B | Full GPU | -1 | 32768 | tg128 | 67.04 ± 0.00 |
