<!-- name: engine/models/src/fetcher
description: From a model name to a registered model on disk: id parsing, which files belong to a variant, download and checks. -->

# Model download (`engine/models/src/fetcher/`)

Everything between "a model name" and "a registered model on disk": what a model id means (a catalog id, a
Hugging Face repo, `hf://`, a URL, with an optional `:QUANT`), which files of the repository belong to the
chosen variant (shards, projector, tokenizer, ONNX companions), downloading them resumably, and registering
the model only when its primary weight file and required assets are there. `cluaiz pull` / `cluaiz run`, the
API's `/api/pull` and CEP `models.download` / `models.discard` all use it, so a model resolves the same
everywhere.

## At a glance

- **Platform Support:** Windows, Linux, macOS. Network: the Cluaiz catalog and Hugging Face over
  HTTPS (`reqwest`).
- **Reusability Level:** Public module of `cluaiz-models` (`cluaiz_models::fetcher`).
- **Crate overview:** [engine/models/README.md](../../README.md) (catalogue resolution,
  download preview, ONNX graph rules).

## How it works

![cluaiz pull: resolve the model id to a repository and variant, plan the files, download with resume, check the package, write the installed ID to the registry; cluaiz list shows that ID](../../../../docs/assets/get-started/model-download.png)

## Interface
- **Resolution (`resolve.rs`):** `resolve(model_id, all, &dyn ResolveUi) -> Resolved`;
  `Resolved` (on disk already / installed under an id / a `DownloadPlan`); `ResolveStep` (what
  to show: resolving, repo found, not in catalog, catalog failed, scanning, tag matched…);
  trait `ResolveUi` (`step`, choose a variant, whether someone is there, pick files for `--all`);
  `FirstVariant` (the no-one-to-ask answer); `default_variant` (Q4_K_M, else the smallest);
  `pull(…) -> Pulled` (resolve with `FirstVariant`, download, register; progress on a channel,
  stopped by `abort`); `discard(model_id)`.
- **Download (`mod.rs`, `downloader.rs`):** `ModelDownloader::install(manifest, files, tx,
  abort)`, `discard`, `uninstall`, `purge_model`, `cleanup_partial_download`,
  `complete_onnx_assets`, `validate_package`, `model_dir`, `get_models_dir`,
  `get_cached_path`, `is_model_cached`, `download_gguf(_async)`; `FileDownloader`,
  `DownloadEvent`, `ABORTED`, `part_path`.
- **Hub and catalog:** `HuggingFaceHub`, `HfTreeItem`, `HfVariant`, `HfRepositoryMetadata`
  (`hf_hub.rs`); `RegistryClient`, `RegistryResolveError`, `parse_hf_repository`,
  `resolve_model_repo(_with_fallback)` (`client.rs`). A catalogue id lookup on cluaiz.com waits
  up to 20 s (10 s to connect); a request that timed out or could not connect is sent once more,
  an answer from the server never is. The error names what happened: `TimedOut` (no answer in
  time on both tries: a slow or stalled connection), `Unreachable` (no connection: offline,
  firewall or proxy), `RateLimited`, `ClientRejected`, `Unavailable`, `InvalidResponse`,
  `NotFound`. A full Hugging Face id (`owner/repo`) never contacts the catalogue.
- **Bundling:** `AssetBundler` (`asset_bundler.rs`); `complete_variants`, `complete_custom`,
  `manifest_variant` (`package_bundler.rs`); `AutoHeal` (`auto_heal.rs`).
- **Export Type:** Public Rust API.
- **Dependencies:** `reqwest`, `tokio`, `serde_json`, the crate's `registry/`, `capabilities`
  and `ModelManifest` / `ModelCatalog`.

## Files
- `resolve.rs`:
  - **Logic:** Splits an optional `:TAG`. A short id that is neither installed nor in the local
    roster is looked up in the online catalog; then the repo is scanned for variants, the tag is
    matched, or the caller chooses (a prompt in the terminal, `FirstVariant` over the API).
- `client.rs`:
  - **Logic:** Catalog resolution: one bounded request with the model id and, for `name:tag`,
    the base id as a fallback. Not found, rate limit, client rejection and service failure stay
    distinct errors; redirects are not followed; complete HF coordinates skip the catalog.
- `hf_hub.rs`:
  - **Logic:** Reads a repository's file tree and metadata, groups files into variants (by
    quantization, multi-shard GGUF sets, ONNX precision), and builds the URL of each asset at the
    manifest's revision. GGUF variants whose quantization the bundled llama.cpp cannot read are left
    out (`split_unloadable`).
- `hf_access.rs`: what a refused (401/403) Hugging Face answer means, for `hf_hub.rs` and
  `downloader.rs`: the gated-repository steps only with `X-Error-Code: GatedRepo`.
- `asset_bundler.rs`:
  - **Logic:** Which companion files a variant needs: config and tokenizer files, the `mmproj`
    projector, MTP and helper GGUFs; PyTorch weights are recognised and left out; the bundle's
    size for the preview.
- `package_bundler.rs`:
  - **Logic:** Manifest-owned multi-graph ONNX packages (speech models with several graphs): the
    manifest's declared layout and default precision replace the generic per-file choice with one
    full bundle. Generic ONNX/STT/GGUF grouping stays in `hf_hub.rs`.
    A package manifest that no contract accepts (for example `Edge0/audio8-TTS-0.1B-ONNX-INT8`,
    whose `runtime_manifest.json` has no `model_family`) removes the ONNX graphs in its folder
    from the choice; when nothing is left, the pull stops with an error naming the manifest.
- `downloader.rs`:
  - **Logic:** `FileDownloader::download_single_file` writes `<name>.part` and renames it when
    every byte has arrived. A dropped connection continues from the `.part` with an HTTP `Range`
    request for as long as bytes keep arriving; a later run of the same download continues too.
  - **Flow:** Progress goes out as `DownloadEvent`s; the `abort` flag stops it and keeps the
    `.part` (a pause). A server that ignores `Range` sends the whole file and the `.part` starts
    over.
- `mod.rs` (`ModelDownloader`):
  - **Logic:** `install` bundles the files, downloads them into the model's vault folder, keeps
    files already on disk, relocates graph-parent files together, keeps shared helper folders,
    and registers the model in `model_registry.json` only when `validate_package` passes (the
    primary weight file exists; an ONNX package has every required asset).
  - **Flow:** `discard` removes what a stopped download left permanently (an installed model is never
    touched; `discard_local` also works offline for `<category>/<folder>` or a `.download.json` id written when a pull starts);
    `uninstall` deletes the folder via `cluaiz_core::delete_path` before removing the registry entry,
    so a failed delete leaves the model installed and usable; `complete_onnx_assets` fetches assets an existing ONNX install is missing.
    `InstalledStateRegistry::load()` and `find()` rescan for unregistered model folders (skipping symlinks, `.part`, and `.download.json` folders)
    so a model restored from the system bin reappears without restart; a folder that is no
    complete model is looked at again only after something in it changed.
- `auto_heal.rs`: fetches a missing config or tokenizer file from listed fallback repositories
  when the model's own repository does not have it.
- `package_tests/bundles.rs`: bundle tests for manifest-owned packages.

## Failure and recovery
- **Connection dropped:** resumes from the `.part` with `Range`; no total timeout, since a large
  file on a slow link takes longer than any fixed limit.
- **User stops (`tasks.cancel`, Ctrl+C):** `ABORTED`; the `.part` stays, so the next pull
  continues. `models.discard` / `discard` deletes it.
- **Server ignores `Range`:** the whole file again; the `.part` starts over.
- **Catalog unavailable or id not found:** a distinct `RegistryResolveError`; a full
  `owner/repo` still works without the catalog.
- **Primary file or ONNX assets missing after download:** nothing is registered; the error names
  the missing assets.
- **Nobody to ask:** the default variant, never a free file pick.
- **HTTP 401/403 from Hugging Face:** the gated-repository steps (accept the license, set
  `HF_TOKEN`) only when the answer carries `X-Error-Code: GatedRepo`; otherwise the error says
  the repository or file does not exist or is private. Hugging Face answers 401 for a missing
  name too (checked 2026-12-15 with `Edge0-AI/Audio8_TTS`, a GitHub-only name), and for an
  invalid token; when a token was sent, the error says it may be invalid.
- **Package manifest no contract accepts:** the ONNX graphs in and below its folder are not
  offered one by one (bundles of accepted manifests stay); with nothing else in the repository
  the pull stops before any download. A free file pick (`--all`) is not filtered: the user gets
  exactly the files chosen.

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| `resolve.rs`: Splits an optional `:TAG` | With nobody to ask, the default is Q4_K_M, else the smallest variant: the first one listed can be the largest, and a script should not start that download. A free pick of files (`--all`) is refused without someone to choose. A tag naming a quantization this build cannot read (`PTQ1_0`) is refused before any download, with the variants that load. | not recorded |
| `hf_access.rs`: "gated" only on `X-Error-Code: GatedRepo` | A pull of a missing name (`Edge0-AI/Audio8_TTS`) told the user to accept a license and set a token, which cannot help. | treating every 401/403 as gated |
| `package_bundler.rs`: graphs of an unaccepted package manifest are left out | `Edge0/audio8-TTS-0.1B-ONNX-INT8` was offered as a 0.04 GB `fast_ar` and a 0.14 GB `slow_ar` "model"; each install lacked the other graphs and the codec and failed at load. | offering each graph on its own |
| `hf_hub.rs`: Reads a repository's file tree and metadata, groups files into variants (by quantization, multi-shard GGUF sets, ONNX precision), and builds the URL of each... | prism-ml's Bonsai repos hold `PQ2_0` and `PTQ1_0` files from their llama.cpp fork next to a `Q2_0` file; the smallest (`PTQ1_0`) was offered and failed only at load, after the download. | not recorded |

## Tests

Part of `cargo test -p cluaiz-models` (2026-12-15 (Windows 11): lib 52 passed, 1 ignored; the fetcher tests are `cargo test -p cluaiz-models --lib -- fetcher`, 22 passed). Pending items: [`models/README.md`](../../README.md#pending).
