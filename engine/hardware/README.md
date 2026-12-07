<!-- name: engine/hardware
description: Finds the machine the Engine runs on (CPU, RAM, disks, GPUs) and how much RAM and VRAM is free now. -->

# Hardware facts (`engine/hardware/`, crate `cluaiz-hw`)

The one place that finds out what machine the Engine runs on (CPU, RAM, disks, GPUs) and how much RAM and VRAM
is free right now. The load planner (`engine/plan`), the runtime (`engine/runtime`), llama and ONNX sessions,
the CLI (`cluaiz status`, `show`) and CEP `system.*` read it. It decides nothing itself.

## At a glance

- **Platform support:** Windows, Linux, macOS. NVIDIA GPUs through NVML (not on macOS). Other GPUs
  (Metal, Vulkan) come from llama.cpp's backends through a callback (`set_backend_gpus`).
- **Reusability level:** shared engine utility; no dependency on other engine crates except
  `cluaiz-core` (home folder, byte units).
- **Dependencies:** `sysinfo` 0.30 (CPU, RAM, disks, OS name), `nvml-wrapper` 0.12 (NVIDIA), `raw-cpuid`
  (x86 cache sizes), `libc` on macOS (`host_statistics64`).

## How it works

![Hardware profile: quick facts at start; unchanged profile reused with free memory measured now; changed or missing profile probed again; free memory measured again before a load](../../docs/assets/engine/hardware-profile.png)

### What the quick facts are

At each process start the saved profile is compared with facts read in milliseconds
(`quick_facts`, `prober.rs:94`): total RAM, logical CPU threads, and each NVIDIA GPU's name and total
VRAM. Any of them changed (RAM by more than 1/32, to allow small differences between boots) means
the deep probe runs again (`hardware_changed`, `prober.rs:114`). A fact that reads as zero is not a
change.

## Interface
| Construct | Kind | Used by |
|---|---|---|
| `HardwareProber::current()` | static fact snapshot (free memory as of process start) | CEP `system.info`, chat types, CLI bootstrap, llama session, ONNX cuDNN driver, builder CI |
| `HardwareProber::with_live_memory()` | the same, with free RAM and free VRAM measured now | `engine/runtime` (host, native load, ONNX host, speech), CEP `models.*`, `cluaiz status` / `show`, llama session |
| `HardwareProber::probe_live_memory()` | `(free RAM, free VRAM of GPU 0)` in bytes, 0 when unknown | llama session, ONNX engine |
| `HardwareProber::calibrate()` | runs the deep probe again and saves it | `cluaiz calibrate` (`cmd/src/main.rs`) |
| `HardwareProber::set_backend_gpus(fn)` | registers llama.cpp's GPU list (first call wins) | `engine/llama/src/native/core.rs` |
| `SystemInfo`, `CpuSubsystem`, `MemorySubsystem`, `StorageSubsystem`, `GpuSubsystem` | serde types; the whole `SystemInfo` is sent as JSON by CEP `system.info` and the snapshot methods | everywhere above |
| `GpuSubsystem::used_only_by_cluaiz` | `Option<bool>`, live, not saved | `engine/plan/src/margin.rs` (a smaller VRAM margin when nothing else can take GPU memory) |
| `MemorySubsystem::is_unified_memory`, `GpuSubsystem::integrated` | RAM shared with the GPU (Apple Silicon, AMD APU, Intel iGPU) | `engine/plan` (count GPU layers in RAM), `cluaiz status` |

### Which fields drive decisions, which are only reported

| Field | Used for a decision | Notes |
|---|---|---|
| `memory.total_bytes`, `available_bytes`, `is_unified_memory` | yes, the planner and load checks | macOS free RAM computed as Activity Monitor does (below) |
| `gpus[*].vram_total_bytes`, `vram_free_bytes`, `integrated`, `used_only_by_cluaiz` | yes, the planner | every NVIDIA GPU gets a live free-VRAM reading (since 2026-11-22; before, only GPU 0); the planner itself still plans on `gpus[0]` (`engine/plan`) |
| `cpu.physical_cores`, `logical_threads` | yes (thread counts, change detection) | |
| `cpu.l1/l2/l3_cache_kb`, `isa_features`, `base/boost_clock_mhz`, `gflops_fp32` | no, reported in JSON only | `boost_clock_mhz` is `base x 1.25`, an estimate, and `gflops_fp32` is built on it |
| `memory.bandwidth_gbps`, `memory_latency_ns`, `speed_mts` | no, reported only | bandwidth and latency from a 64 MB read loop and a pointer chase (`benchmark_memory`); `speed_mts` on Windows from `Win32_PhysicalMemory` (the slowest module's `ConfiguredClockSpeed`, else `Speed`), 0 on Linux and macOS |
| `storage[*]` (mount point, size, free space, drive type) | no, reported only | no read or write speed since 2026-11-22 (below); `drive_type` is `SSD`, `HDD` or `Unknown`, read per disk |
| `gpus[*].pcie_*`, `compute_capability` | no (`compute_capability` is shown by CEP `system.info`) | |
| `GpuSubsystem::estimated_vram_bandwidth_gbps()` | no caller | a table by VRAM size, not a measurement |

## Files
- `src/prober.rs`
  - **Cache layers:** an in-process `RwLock<Option<SystemInfo>>`, then `hardware_profile.json` in the
    home's `config/`. The deep probe (memory benchmark, PowerShell/WMI calls) takes
    seconds, so it runs once per machine, not per process.
  - **One NVML session per process:** `NVML` (a `Lazy`) calls `nvmlInit` once and is never shut
    down. Before 2026-12-07 every reading (`quick_facts`, `live_snapshot`, `probe_gpus`) called
    `Nvml::init` and dropped it. Run 115 on an L4 GPU saw one eventfd stay open per chat or tool request
    (each request reads free VRAM through `probe_live_memory`); 966 of 1,017 descriptors were eventfds
    and the Engine stopped at the 1,024 open-file limit. Run 116 on a CPU VM (no NVML) found no leak with
    the old code (20 chats: eventfd count 1 before and after), so the per-request driver session is the
    GPU-only code on that path. Confirming the count stays flat on a GPU is in Pending.
  - **Live memory:** `live_snapshot` uses that session and reads, for every NVIDIA GPU, its free
    memory and whether any other process or a display uses it; `apply_memory_snapshot` writes each
    reading into the GPU with the same NVML index (a Metal or Vulkan backend GPU has no NVML reading
    and keeps its numbers) (`used_only_by_this_process`: no active display, not a
    Windows WDDM device, every compute and graphics process is this one).
  - **Zero is a real reading:** `apply_memory_snapshot` writes 0 free bytes when the OS says 0, and
    keeps the old number only when the query failed (test below). Before this, an exhausted GPU kept
    showing its start-up free memory.
  - **macOS free RAM:** `macos_available_ram` = total minus app memory (internal pages not purgeable),
    wired and compressor pages, from `host_statistics64`. Why: sysinfo 0.30 reported 0.00 GB free on a
    16 GB M5 Mac once memory was compressed, and the planner refused a 2.9 GB model (comment at
    `prober.rs:642`, test `macos_free_ram_is_total_minus_app_wired_and_compressed`).
  - **Windows Server names:** sysinfo calls every build from 22000 "Windows 11"; for a server the long
    product name and kernel build are used instead (`os_name_and_version`).
- `src/types.rs`: the serde types. `used_only_by_cluaiz` is `#[serde(skip)]` (changes all the time);
  `integrated` has a default so older profiles load.
- `src/lib.rs`: re-exports.

Removed on 2026-11-21: `telemetry.rs` (a polling thread with "gears" that no code called); live
numbers come from CEP `system.live`.

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| Deep probe once, saved in `hardware_profile.json`, re-run on a quick-facts change | the deep probe takes seconds; RAM added or a resized VM must still be noticed (test `saved_profile_is_stale_after_ram_cpu_or_gpu_changes`) | probe at every start; or never re-probe without `calibrate` |
| Free memory measured live for planning (`with_live_memory`) | free RAM and VRAM change between start-up and a model load | plan from the start-up numbers |
| Non-NVIDIA GPUs from llama.cpp's backends, not a second probing library | llama.cpp is what will use the GPU; its device list and free memory are the numbers that matter for a load | a vendor library per GPU type |
| macOS free RAM computed from `host_statistics64` | sysinfo's figure was 0 on a compressed-memory Mac (above) | trust sysinfo |
| No disk speed test (removed 2026-11-22, with `read_speed_mbps` / `write_speed_mbps`) | it wrote 5 MB to the drive root, which fails without admin rights on Windows (0 in a saved profile on 2026-11-21); the file was read back right after it was written, so the read number may come from the OS file cache (not measured); and no code read the two fields (searched in the Engine and `cluaiz-app` on 2026-11-22: only saved profiles had them) | write the test file in the Cluaiz home |
| `drive_type` from sysinfo's per-disk `DiskKind` (since 2026-11-22) | the old code asked PowerShell for the first physical disk's media type and gave that to every drive, prefixed "NVMe/"; on Linux it read `nvme0n1` for every drive | `Get-PhysicalDisk` joined to each volume per drive letter (more PowerShell calls, Windows only) |
| One NVML session for the process (2026-12-07) | an init/shutdown pair per reading left an eventfd open on CUDA machines (run 115); one session is also faster | raise the open-file limit (hides the leak) |
| `used_only_by_cluaiz` is `None` when unreadable | the planner then keeps its normal margin rather than guessing a smaller one | default to `false` or `true` |

## Tested

| Test (`cargo test -p cluaiz-hw`) | What it proves |
|---|---|
| `test_zero_free_memory_is_not_replaced_by_stale_startup_values` | a failed query keeps the old number; a reading of 0 is written as 0 |
| `every_nvidia_gpu_gets_its_own_live_free_vram` | two NVIDIA GPUs each get their own free VRAM and `used_only_by_cluaiz`, matched by index, in any order; a non-NVIDIA GPU keeps its numbers |
| `saved_profile_is_stale_after_ram_cpu_or_gpu_changes` | same facts (RAM 100 MB less) = not stale; zeros = not stale; RAM, threads or GPU list changed = stale |
| `macos_free_ram_is_total_minus_app_wired_and_compressed` | the Activity Monitor formula on the M5 numbers; more in use than the total gives 0, not an overflow |
| `drive_type_is_read_per_disk` | each sysinfo disk kind maps to its own label (a unit check; which kind sysinfo reports for a disk is sysinfo's) |
| `memory_speed_is_the_slowest_module` | the memory speed is the slowest module's number; blank, zero and non-number lines are skipped; nothing readable gives 0 |
| `backend_gpus_fill_in_only_when_nvml_finds_none` | Metal/Vulkan devices are used only when NVML found nothing |
| `integrated_backend_gpu_shares_the_ram` | an integrated GPU marks the memory as unified |
| `live_readings_leave_no_descriptor_open` (Linux) | 200 live readings leave the process's eventfd count unchanged; it proves the fix only on a machine with an NVIDIA driver (on a CPU machine NVML is absent and the count is flat either way) |
| `this_machine_matches_a_fresh_probe` (ignored) | a fresh deep probe on this machine is not seen as a change; run with `--ignored` |

Result on 2026-11-22 (Windows 11): 8 passed, 1 ignored. On that machine `Get-CimInstance Win32_PhysicalMemory` gave two modules with `Speed` 4800 and `ConfiguredClockSpeed` 4800.

Real machines: every run in [`test/benchmarks/`](../../test/benchmarks/README.md) loads models
through these numbers. The macOS RAM formula and the backend GPUs come from the M5 Mac run
[`test/mac/runs/2026-10-28-m5-air-16gb/`](../../test/benchmarks/release-and-platforms.md#mac-m5) (free RAM read
as 0.00-0.75 GB of 16 GB, Metal unused; fixed in `07cf30fa`, not rerun on a real Mac since). Not tested anywhere: AMD or Intel GPUs
through Vulkan on Windows.

## Failure and recovery

| Failure | What the code does |
|---|---|
| `hardware_profile.json` missing or unreadable | deep probe, then saved |
| Profile cannot be saved | ignored; the next process probes again |
| NVML missing (no NVIDIA driver, macOS) | no NVIDIA GPUs; backend GPUs fill in if llama.cpp registered them |
| A live query fails | the old free-memory number is kept (`apply_memory_snapshot`) |
| PowerShell or `Win32_PhysicalMemory` cannot be read | `speed_mts` stays 0 (before 2026-11-22 it was always 0 on current Windows: the old code ran `wmic`, which is not installed there; `where wmic` found nothing on the dev machine) |
| A poisoned cache lock | recovered (`PoisonError::into_inner`): the last cached profile is still used |

## Sources

- sysinfo 0.30 (`System`, `Disks`), nvml-wrapper 0.12 (`Device::memory_info`,
  `running_compute_processes`, `driver_model`), Apple `host_statistics64` / `vm_statistics64`
  (through `libc`).
- Planner use of these numbers: [`engine/plan/README.md`](../plan/README.md).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| The eventfd fix is not yet checked on a CUDA machine | the leak appears only with an NVIDIA driver; the CPU VM of run 116 has none | run `cargo test -p cluaiz-hw live_readings` and 500 chat requests with an eventfd count on a GPU VM |
| The multi-GPU reading is checked by a unit test only | the dev machine has one GPU; two real NVIDIA GPUs were not tested | a run on a machine with two NVIDIA GPUs |
| `drive_type` does not say NVMe or SATA | a reader cannot tell the bus | `Get-PhysicalDisk` `BusType` per volume |
| Reported-only estimates (`boost_clock_mhz`, `gflops_fp32`, `estimated_vram_bandwidth_gbps`) | they are marked as estimates in the code (`types.rs`) and here, but the JSON field names do not say so | rename them in a versioned API change, or remove them (the App may read them) |
