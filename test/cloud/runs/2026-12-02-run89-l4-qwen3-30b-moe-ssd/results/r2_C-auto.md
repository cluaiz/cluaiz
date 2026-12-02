| model | size | params | placement | ngl | n_ctx | test | t/s |
| ----- | ---: | -----: | --------- | --: | ----: | ---: | --: |
| qwen3moe 30B.A3B Q4_K - Medium | 17.28 GiB | 30.53 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | pp512 | 14.79 ± 0.05 |
| qwen3moe 30B.A3B Q4_K - Medium | 17.28 GiB | 30.53 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | pp2048 | 14.15 ± 0.34 |
| qwen3moe 30B.A3B Q4_K - Medium | 17.28 GiB | 30.53 B | MoE split (attention on GPU, experts in RAM) | -1 | 16384 | tg128 | 15.61 ± 2.41 |
