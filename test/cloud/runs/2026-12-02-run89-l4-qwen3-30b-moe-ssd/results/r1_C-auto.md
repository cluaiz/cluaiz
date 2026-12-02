| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen3moe 30B.A3B Q4_K - Medium | 17.28 GiB | 30.53 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | pp512 | 18.09 ± 0.66 |
| qwen3moe 30B.A3B Q4_K - Medium | 17.28 GiB | 30.53 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | pp2048 | 14.28 ± 0.07 |
| qwen3moe 30B.A3B Q4_K - Medium | 17.28 GiB | 30.53 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | tg128 | 15.77 ± 4.12 |
