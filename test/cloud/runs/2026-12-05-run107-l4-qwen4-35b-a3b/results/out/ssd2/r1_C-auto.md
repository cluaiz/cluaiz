| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | pp512 | 97.47 ± 0.00 |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | tg128 | 24.96 ± 0.00 |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | tg400 | 39.19 ± 0.00 |
