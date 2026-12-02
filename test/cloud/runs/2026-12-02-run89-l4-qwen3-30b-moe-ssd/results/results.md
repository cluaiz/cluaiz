## Serve runs (one load per run): generation t/s of the four prompts, prompt t/s of the long prompts

| Run | code | chat | list | long | pp512 | pp2048 | pp4096 | prompt tokens (pp rows) | disk / time |
|---|---|---|---|---|---|---|---|---|---|
| r1_C-auto-serve | 4.49 | 19.49 | 10.24 | 20.10 | 15.92 | 113.33 |  | 520, 2156 | rc 0, major faults 30448, read 0 MiB from disk, 329 s |
| r2_C-auto-serve | 4.32 | 22.47 | 9.65 | 18.18 | 17.37 | 117.10 |  | 520, 2156 | rc 0, major faults 27389, read 0 MiB from disk, 332 s |
| r3_C-auto-serve | 4.08 | 19.39 | 9.32 | 20.00 | 16.05 | 115.25 |  | 520, 2156 | rc 0, major faults 30897, read 0 MiB from disk, 340 s |
| r1_C-serve | 4.09 | 15.07 | 8.32 | 14.32 | 18.66 | 123.68 |  | 520, 2156 | rc 0, major faults 113136, read 0 MiB from disk, 356 s |
| r2_C-serve | 4.15 | 16.35 | 7.99 | 14.51 | 18.76 | 122.19 |  | 520, 2156 | rc 0, major faults 110078, read 0 MiB from disk, 350 s |
| r3_C-serve | 4.18 | 16.08 | 8.12 | 13.98 | 18.13 | 108.65 |  | 520, 2156 | rc 0, major faults 114785, read 0 MiB from disk, 356 s |
| r1_L-serve | 3.07 | 7.88 | 6.44 | 9.12 | 11.28 | 24.18 |  | 523, 2161 | rc 0, major faults 229618, read 0 MiB from disk, 516 s |
| r2_L-serve | 3.19 | 9.36 | 6.62 | 8.96 | 11.21 | 25.32 |  | 523, 2161 | rc 0, major faults 213980, read 0 MiB from disk, 502 s |
| r3_L-serve | 3.01 | 9.36 | 6.37 | 7.44 | 11.23 | 24.48 |  | 523, 2161 | rc 0, major faults 219251, read 0 MiB from disk, 517 s |
| r1_L-serve-mc | 3.54 | 14.29 | 7.62 | 12.37 | 18.06 | 66.82 |  | 523, 2161 | rc 0, major faults 138097, read 0 MiB from disk, 377 s |
| r2_L-serve-mc | 3.76 | 13.48 | 8.12 | 11.77 | 17.58 | 68.86 |  | 523, 2161 | rc 0, major faults 135040, read 0 MiB from disk, 375 s |
| r3_L-serve-mc | 3.89 | 15.22 | 8.09 | 12.17 | 18.75 | 69.42 |  | 523, 2161 | rc 0, major faults 126289, read 0 MiB from disk, 370 s |

### Median (range) of the rounds

| Config | code | chat | list | long | pp512 | pp2048 | pp4096 |
|---|---|---|---|---|---|---|---|
| C-auto-serve | 4.32 (4.08-4.49) | 19.49 (19.39-22.47) | 9.65 (9.32-10.24) | 20.00 (18.18-20.10) | 16.05 (15.92-17.37) | 115.25 (113.33-117.10) |  |
| C-serve | 4.15 (4.09-4.18) | 16.08 (15.07-16.35) | 8.12 (7.99-8.32) | 14.32 (13.98-14.51) | 18.66 (18.13-18.76) | 122.19 (108.65-123.68) |  |
| L-serve | 3.07 (3.01-3.19) | 9.36 (7.88-9.36) | 6.44 (6.37-6.62) | 8.96 (7.44-9.12) | 11.23 (11.21-11.28) | 24.48 (24.18-25.32) |  |
| L-serve-mc | 3.76 (3.54-3.89) | 14.29 (13.48-15.22) | 8.09 (7.62-8.12) | 12.17 (11.77-12.37) | 18.06 (17.58-18.75) | 68.86 (66.82-69.42) |  |

## Bench runs (one load per run): t/s

| Run | pp512 | pp2048 | pp4096 | tg128 | disk / time |
|---|---|---|---|---|---|
| r1_C-auto | 18.09 | 14.28 |  | 15.77 | rc 0, major faults 188904, read 0 MiB from disk, 692 s |
| r2_C-auto | 14.79 | 14.15 |  | 15.61 | rc 0, major faults 176378, read 0 MiB from disk, 690 s |
| r3_C-auto | 15.98 | 14.77 |  | 15.33 | rc 0, major faults 184577, read 0 MiB from disk, 685 s |
| r1_L-bench | 12.00 | 13.86 |  | 7.54 | rc 0, major faults 211731, read 0 MiB from disk, 748 s |
| r2_L-bench | 12.27 | 13.36 |  | 7.98 | rc 0, major faults 189280, read 0 MiB from disk, 747 s |
| r3_L-bench | 15.22 | 17.31 |  | 8.67 | rc 0, major faults 195241, read 0 MiB from disk, 645 s |
| r1_L-bench-mc |  |  |  |  | rc 1, major faults 5853, read 0 MiB from disk, 4 s |
| r2_L-bench-mc |  |  |  |  | rc 1, major faults 5855, read 0 MiB from disk, 4 s |
| r3_L-bench-mc |  |  |  |  | rc 1, major faults 5854, read 0 MiB from disk, 4 s |

### Median (range) of the rounds

| Config | pp512 | pp2048 | pp4096 | tg128 |
|---|---|---|---|---|
| C-auto | 15.98 (14.79-18.09) | 14.28 (14.15-14.77) |  | 15.61 (15.33-15.77) |
| L-bench | 12.27 (12.00-15.22) | 13.86 (13.36-17.31) |  | 7.98 (7.54-8.67) |
| L-bench-mc |  |  |  |  |
