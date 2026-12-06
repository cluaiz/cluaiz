# Run 110 (2026-12-06): stream split speed on the L4, and the run 107 gaps to the 0.2.0 release

GCP `cluaiz-32gb` (g2-standard-8, NVIDIA L4, 32 GB RAM), the machine of run 107. Run 89's case with run 107's
script: Qwen3-30B-A3B-Instruct-2507 Q4_K_M, 8 GB of VRAM left free, a 12 GB RAM cgroup, page cache dropped,
`CLUAIZ_MTP=off`, `cluaiz serve` with four prompts plus pp512 / pp2048 prompts, and `cluaiz bench`; 3 rounds.
Builds: `cargo build -p cmd --release` on the VM (`scripts/b110.sh`); the release is the 0.2.0 binary run 89
checked by SHA256. Measurement: `scripts/r110.sh`; table: `scripts/summ110.py results/out1`.

## Results (t/s, median of 3 rounds, range in brackets; `results/out1`)

| build | code | chat | list | long | pp512 prompt | pp2048 prompt | bench pp512 | bench tg128 | bench tg400 |
|---|---|---|---|---|---|---|---|---|---|
| release 0.2.0 | 6.49 | 29.75 | 11.53 | 18.05 (18.03-18.23) | 23.37 (21.25-23.66) | 137.11 | 21.50 | 10.05 | 27.83 |
| cff85662 (old fork 96b0cfb2) | 6.49 | 29.75 | 11.47 | 18.01 (17.58-18.03) | 20.26 (19.66-20.37) | 138.45 | 21.29 | 9.89 | 27.83 |
| d4d6542a (fork b13004, before the split) | 6.42 | 30.47 | 11.81 | 17.09 (16.72-17.42) | 20.62 (19.70-21.72) | 143.12 | 21.47 | 9.76 | 27.86 |
| e3210e01 (HEAD, after the split) | 6.44 | 30.76 | 11.87 | 17.34 (16.96-17.42) | 20.05 (19.65-21.18) | 135.10 | 21.49 | 9.79 | 28.00 |

## Answers

1. Stream split (d4d6542a to e3210e01): no slowdown. Every column moves less than its round-to-round range
   (long 17.09 to 17.34, chat 30.47 to 30.76, bench tg128 9.76 to 9.79).
2. The long prompt's generation gap (run 107: 5%) starts with the fork sync: cff85662 18.01, d4d6542a 17.09.
   The two builds differ in the llama.cpp fork (upstream b13004 merged) and its Engine-side mirror changes.
   Not traced inside upstream's 597 commits.
3. The serve pp512 gap (run 107: 12%) is already there at cff85662, before the fork sync. From v0.2.0 to
   cff85662, `engine/llama/src` changed only two message strings, and the fork commit is the same. The tag
   v0.2.0 itself, built on this VM, gives the slower number: round 1 pp512 prompt 19.64 t/s, long 18.02,
   52,691 MiB read from disk in the serve round (`results/out2-partial`; the run was stopped after round 1 of
   its serve config). The release binary read 51,600-52,200 MiB per serve round, our builds
   52,300-52,900 MiB. So the gap comes from how the release binary was built (CI toolchain and flags), not
   from Engine code after 0.2.0. Which build setting it is was not found.

## Not done

- v0.2.0 built on the VM: only 1 serve round and 2 bench rounds; the release binary was not run a second
  time next to it (VM stopped on the owner's request).
- The build setting behind the release binary's faster 520-token prefill.
