<!-- name: engine/models/src/registry
description: Which models are installed and where: model_registry.json, the vault folders and model slots. -->

# Installed models registry (`engine/models/src/registry/`)

Which models exist and where: the **installed state** (`<CLUAIZ_HOME>/config/model_registry.json`, one entry
per installed model with its folder, files, slot and capabilities), the **vault** (one folder per model
category under `<CLUAIZ_HOME>/models/`), the **roster** (installed models plus the Cluaiz model library
templates, used to resolve short ids), discovery of model folders copied in by hand, and a RAM/VRAM health
check for recommendations.

![cluaiz pull ends by writing the installed ID to model_registry.json, which cluaiz list shows](../../../../docs/assets/get-started/model-download.png)

## At a glance

- **Platform Support:** Windows, Linux, macOS (JSON files and folder scans).
- **Reusability Level:** The one record of installed models: the CLI (`list`, `show`,
  `rm`, `run`), the API (`/v1/models`, a request's `model`), CEP `models.*` and the planner read it.

## How it works

```mermaid
flowchart LR
    DL["fetcher · ModelDownloader::install"]
    REG["installed_state.rs<br/>InstalledStateRegistry"]
    FILE["config/model_registry.json"]
    VAULT["vault.rs · ModelVault<br/>models/chat · ingest · embedding · tts · stt"]
    DISC["discovery.rs · AutonomousDiscovery<br/>provisioner.rs"]
    CAT["catalog.rs · ModelCatalog<br/>load_roster · library templates"]
    AUD["auditor.rs · HardwareAuditor"]
    USERS["CLI · API · CEP · planner"]

    DL -->|"register_model"| REG
    REG <--> FILE
    VAULT --> DISC --> CAT
    REG -->|"sync_from_disk"| VAULT
    CAT --> USERS
    REG --> USERS
    AUD --> CAT
```

## Interface
- **`installed_state.rs`:** `InstalledStateRegistry::{get_registry_path, load, find, id_for_path,
  save, register_model, unregister_model, get_models_for_slot, entry_for_folder,
  sync_from_disk}`.
- **`vault.rs`:** `ModelVault::{root_dir, session_dir, ingest_dir, embedding_dir, tts_dir, stt_dir}`.
- **`catalog.rs`:** `ModelCatalog::{load_roster, fetch_external_registry, load_installation_file,
  get_recommendations}`, `REGISTRY_URL` (the model library on jsDelivr).
- **`discovery.rs`:** `AutonomousDiscovery::index_models(base_path)`; **`provisioner.rs`:**
  `Provisioner::provision_models`.
- **`auditor.rs`:** `HardwareAuditor::audit_performance(ram_required, requires_gpu) -> HealthStatus`.
- **Export Type:** Public Rust API of `cluaiz-models`.
- **Dependencies:** `serde_json`, `tracing`, `cluaiz_core` (home folder), the crate's `types/`,
  `taxonomy/`, `capabilities` and `gguf`.

## Files
- `installed_state.rs`:
  - **Logic:** `load` reads the file (parsed once and kept in RAM, keyed by the content hash, so
    an unchanged file is not parsed again), drops entries whose folder or primary weight file is
    gone (deleted outside Cluaiz), refreshes capabilities read from the weights, and saves when
    either changed. `find` takes the exact id, the id without `.gguf`, or the same id in another
    case, and only when the primary weight file is on disk; it never writes.
  - **Flow:** `register_model` / `unregister_model` → `save` (writes the JSON and replaces the RAM
    copy). `sync_from_disk` registers every model folder in the category folders that is not in
    the registry yet (copied by hand, or downloaded while registration was missing); registered
    models are left as they are, so a server start only probes new folders.
  - **Tests:** `installed_state_tests.rs`.
- `vault.rs`: the category folders under `<CLUAIZ_HOME>/models/` (`chat`, `ingest`, `embedding`,
  `tts`, `stt`).
- `catalog.rs`: `load_roster` = models found in the vault (`AutonomousDiscovery`) plus the model
  library templates (`models/library` in the repository or the install), keyed by lower-case id;
  `fetch_external_registry` reads the library from `REGISTRY_URL`; `get_recommendations` ranks
  library models for this machine's RAM and GPU.
- `discovery.rs`: walks a folder and builds a manifest per model folder from what its files say.
  `provisioner.rs` is a thin entry over it.
- `auditor.rs`: `HealthStatus` for a model's RAM need and GPU requirement against this machine.

## Failure and recovery
- **Model folder deleted by hand:** its entry is dropped on the next `load`.
- **Model folder copied in by hand:** registered by `sync_from_disk` at server start.
- **Registry file missing:** read as an empty registry; `sync_from_disk` registers the model
  folders again from what their files say.
- **Registry file not valid JSON:** kept as `model_registry.json.broken-<unix seconds>` (so the
  next save does not write over it), a warning goes to the log, and the folders are registered
  again. Values that existed only in the old entries (such as a chosen id) are rebuilt from the
  files; the old file still holds them.
- **Crash while saving:** every write goes to a temporary file of its own
  (`model_registry.json.<pid>-<n>.tmp`) and is renamed over the registry, so the file is never
  left half written.
- **Two changes at once (since 2026-12-07):** `load`, `register_model`, `unregister_model`,
  `sync_from_disk` and `save` hold one lock (`UPDATE`) from the read to the write, so one change
  never writes over another. Before, every writer used the same `model_registry.json.tmp`: in run 115
  (4 users and a switch to a split model at once) a second writer emptied that file while the first
  renamed it, readers found an empty file ("EOF ... line 1 column 0"), set it aside as `.broken-*`
  and registered the folders again, losing `huggingface_repo`, the quantization and the split
  model's main file. Not taken: retrying a failed parse (it hides a real broken file) or a lock file
  on disk (no other process writes the registry).
- **Library not reachable:** `fetch_external_registry` returns the error; the local roster still
  works.

## Tests

Part of `cargo test -p cluaiz-models` (2026-11-21 (Windows 11): 50 passed, 8 ignored).
`readers_during_writes_always_see_a_whole_registry` (2026-12-07): 4 threads write the registry 100
times each while 4 threads read it 200 times each; every read has both entries with their saved
`huggingface_repo`, and no temporary or `.broken-*` file is left (`cargo test -p cluaiz-models --lib
registry`: 8 passed on Windows 11). End to end: run 116 (50 model switches under load). Pending items: [`models/README.md`](../../README.md#pending).
