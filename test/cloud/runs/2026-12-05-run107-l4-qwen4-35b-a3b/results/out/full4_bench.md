| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | Full GPU | -1 | 16384 | pp512 | 1597.00 ± 1196.72 |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | Full GPU | -1 | 16384 | pp2048 | 285.55 ± 2.82 |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | Full GPU | -1 | 16384 | tg128 | 61.50 ± 0.01 |
