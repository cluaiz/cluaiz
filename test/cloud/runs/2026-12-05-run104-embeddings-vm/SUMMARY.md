# Run 104 (2026-12-05): embeddings on cloud VMs: small machine, GPU, S3, crash

Google Cloud Spot VMs, Ubuntu 24.04, release builds of commit 4f6f6b3f (`cargo build -p cmd --release`;
`--no-default-features` on CPU machines). Every Engine ran with its own `CLUAIZ_HOME` under `~/homes`
on port 8011. Embedding models pulled with `cluaiz pull`: bge-small-en-v1.5 Q4_K_M and all-MiniLM-L6-v2
Q4_K_M (384 dims). Scripts: `scripts/` (copies of run 103's with `RUN_STORAGE` / `RUN_EMBEDDINGS`
switches, plus `crash_test.py`, `setup.sh`, `run104.sh`, `small_vm.sh`).

| Machine | Use |
|---|---|
| `e2-standard-8` (8 vCPU, 32 GB), us-central1-a | build; Postgres 16, MariaDB 10.11, MongoDB 8.0, moto (an S3-compatible server; MinIO's download URLs answer HTTP 410) |
| `e2-medium` (2 vCPU, 4 GB, `free -m`: 3,908 MB), us-central1-a | the small machine: the build VM's binary and models; embedding defaults |
| `g2-standard-8` (NVIDIA L4, 23 GB), us-central1-b, image `common-cu129-ubuntu-2404-nvidia-580` | CUDA build; `embeddings.device: gpu` |

## Results

| Test | Result | Raw |
|---|---|---|
| Store tests `memory::` on Postgres, MariaDB, MongoDB and S3 (moto): conformance + embeddings lifecycle | 60 passed, 0 failed, 1 ignored | `raw/build_vm/stores.out` |
| End to end, files store, 3,000 messages | 20 checks, 0 failed; search over 3,000 vectors p50 13 ms, max 112 ms | `raw/build_vm/e2e_files.out` |
| End to end, sessions in Postgres (`primary: pg`), 1,000 messages | 20 checks, 0 failed; search p50 36 ms | `raw/build_vm/e2e_postgres.out` |
| End to end, sessions in MongoDB with assets in S3 (moto), 1,000 messages | 20 checks, 0 failed; search p50 30 ms | `raw/build_vm/e2e_mongo_s3.out` |
| kill -9 mid-queue, build VM, 1,500 messages | killed at 392 embedded; after restart 1,500 of 1,500 in 12 s; 0 duplicate vector lines | `raw/build_vm/crash_vm.out` |
| Small machine, embedding defaults (mode auto = idle, 4 texts a batch, 120 texts a minute), 1,000 messages | 20 checks, 0 failed; 1,000 messages in 477.1 s (2.1 a second: the 120-a-minute limit); search p50 9 ms; Engine peak RSS 110 MB (sampled every second) | `raw/small_vm/e2e_small.out`, `raw/small_vm/small_rss.out` |
| kill -9 mid-queue, small machine, 600 messages | killed at 160; after restart 600 of 600; 0 duplicates | `raw/small_vm/crash_small.out` |
| GPU, `device: gpu`, 3,000 messages | 20 checks, 0 failed; the server log shows the embedding model on the GPU (`bge-small ... took 0.26 GB on the GPU`); search p50 6 ms | `raw/gpu_vm/e2e_gpu.out` |

The "big session" lines print a texts-per-second figure; in every run the queue's per-minute limit
(600, or 120 on the small machine) was the cap (`queue.state` "waiting"), not the model. The label
"CPU, debug build" in those lines was a fixed string of the script (fixed afterwards: `RUN_LABEL`);
the builds above are release builds.

## Found in this run

- The first VM build failed: `audiopus_sys` needs `autoreconf` (autoconf, automake, libtool), which the
  release workflow installs and `setup.sh` did not; added to `setup.sh`.
- The embeddings commit f43d1cfc did not compile: a hunk of `config.rs` staged around another agent's
  uncommitted change landed inside the `engine` arm. Fixed in 4f6f6b3f; the builds above are of it.

## Rerun

```bash
SERVERS=1 bash scripts/setup.sh                 # build VM (repo.bundle in ~)
bash scripts/run104.sh build && bash scripts/run104.sh stores && bash scripts/run104.sh pull
TAG=files bash scripts/run104.sh e2e; bash scripts/run104.sh modes; bash scripts/run104.sh crash
bash scripts/small_vm.sh                        # small VM, with small.tgz from the build VM
```
