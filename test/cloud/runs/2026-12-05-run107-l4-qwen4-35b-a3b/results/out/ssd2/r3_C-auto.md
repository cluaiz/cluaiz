| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | pp512 | 103.57 ± 0.00 |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | tg128 | 25.55 ± 0.00 |
| qwen4exp 35B.A3B IQ4_XS - 4.25 bpw | 29.83 GiB | 56.38 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | tg400 | 38.54 ± 0.00 |
