use super::*;

/// Inspects raw binary bytes of `onnxruntime_providers_cuda.dll` / `libonnxruntime_providers_cuda.so`
/// to determine whether the provider was compiled against CUDA 13 or CUDA 12.
pub fn detect_cuda_variant_from_provider_bytes(bytes: &[u8]) -> Option<&'static str> {
    // cuBLAS is named only for the CUDA major the provider links. Both cudart names appear in the
    // CUDA 12 and the CUDA 13 builds of ONNX Runtime 1.28, so they decide only without a cuBLAS name.
    const MARKERS: &[(&[u8], &str)] = &[
        (b"cublas64_13.dll", "cuda13"),
        (b"libcublas.so.13", "cuda13"),
        (b"cublas64_12.dll", "cuda12"),
        (b"libcublas.so.12", "cuda12"),
        (b"cudart64_13.dll", "cuda13"),
        (b"libcudart.so.13", "cuda13"),
        (b"cudart64_12.dll", "cuda12"),
        (b"libcudart.so.12", "cuda12"),
    ];
    MARKERS
        .iter()
        .find(|(marker, _)| bytes.windows(marker.len()).any(|w| w.eq_ignore_ascii_case(marker)))
        .map(|(_, variant)| *variant)
}

/// Returns candidate directories where the active `onnxruntime_providers_cuda` binary may reside,
/// ordered from most authoritative (current executable dir and `ort.pyke.io` cache) to `drivers_dir`.
pub(super) fn provider_search_dirs(drivers_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let dfbin = PathBuf::from(local_app_data).join("ort.pyke.io").join("dfbin");
        for target_entry in std::fs::read_dir(&dfbin).into_iter().flatten().flatten() {
            for hash_entry in std::fs::read_dir(target_entry.path()).into_iter().flatten().flatten() {
                dirs.push(hash_entry.path());
            }
        }
    }
    dirs.push(drivers_dir.to_path_buf());
    dirs
}

/// The ONNX Runtime CUDA provider libraries (the shared bridge and the CUDA provider itself).
pub(super) const PROVIDER_FILES: [&str; 2] = if cfg!(windows) {
    ["onnxruntime_providers_shared.dll", "onnxruntime_providers_cuda.dll"]
} else {
    ["libonnxruntime_providers_shared.so", "libonnxruntime_providers_cuda.so"]
};

/// Synchronizes `onnxruntime_providers_shared` and `onnxruntime_providers_cuda` from the build/cache
/// directory into `drivers_dir` when present, avoiding stale ABI mismatches.
pub fn sync_ort_provider_binaries_to_drivers_dir(drivers_dir: &Path) {
    let search_dirs = provider_search_dirs(drivers_dir);
    for file_name in &PROVIDER_FILES {
        let dest = drivers_dir.join(file_name);
        for dir in &search_dirs {
            if dir == drivers_dir {
                continue;
            }
            let candidate = dir.join(file_name);
            if let Ok(meta) = std::fs::metadata(&candidate) {
                if meta.is_file() && meta.len() > 0 {
                    let needs_copy = std::fs::metadata(&dest).map(|d| d.len() != meta.len()).unwrap_or(true);
                    if needs_copy {
                        let _ = std::fs::create_dir_all(drivers_dir);
                        let _ = std::fs::copy(&candidate, &dest);
                    }
                    break;
                }
            }
        }
    }
}

/// Detects whether the installed `onnxruntime_providers_cuda` binary targets `"cuda12"` or `"cuda13"`.
/// Defaults to `"cuda12"` when no provider binary is found or when no import marker matches.
pub fn detect_provider_cuda_variant(drivers_dir: &Path) -> &'static str {
    for dir in provider_search_dirs(drivers_dir) {
        for name in ["onnxruntime_providers_cuda.dll", "libonnxruntime_providers_cuda.so"] {
            if let Some(variant) = provider_variant(&dir.join(name), drivers_dir) {
                return variant;
            }
        }
    }
    "cuda12"
}

/// File in `drivers_dir` remembering the last provider binary's variant with its size, time and path
pub(super) const VARIANT_RECORD: &str = "cuda_provider_variant.txt";

/// The CUDA variant of one provider binary. The binary is ~260 MB, so the answer is kept (in memory
/// and in `VARIANT_RECORD`) by its size, modification time and path, and the file is read again
/// only when it changes, not on every command and model load.
pub(super) fn provider_variant(path: &Path, drivers_dir: &Path) -> Option<&'static str> {
    static SEEN: Mutex<Vec<(String, &'static str)>> = Mutex::new(Vec::new());
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let stamp = format!("{}\t{}\t{}", meta.len(), modified, path.display());
    let known = |variant: &str| ["cuda12", "cuda13"].into_iter().find(|v| *v == variant);

    if let Some(variant) = SEEN.lock().ok()?.iter().find(|(s, _)| *s == stamp).map(|(_, v)| *v) {
        return Some(variant);
    }
    let record = drivers_dir.join(VARIANT_RECORD);
    let recorded = std::fs::read_to_string(&record).ok().and_then(|text| {
        let (variant, rest) = text.trim_end().split_once('\t')?;
        (rest == stamp).then(|| known(variant)).flatten()
    });
    let variant = match recorded {
        Some(variant) => variant,
        None => {
            let variant = detect_cuda_variant_from_provider_bytes(&std::fs::read(path).ok()?)?;
            if drivers_dir.is_dir() {
                let _ = std::fs::write(&record, format!("{variant}\t{stamp}"));
            }
            variant
        }
    };
    if let Ok(mut seen) = SEEN.lock() {
        seen.push((stamp, variant));
    }
    Some(variant)
}

/// A leftover `.part` file (an archive of an older version, a library cut off while it was copied)
/// untouched for an hour is not in progress, so it is removed. The archives in `keep` stay: the next
/// download continues from them.
pub(super) fn remove_stale_downloads(drivers_dir: &Path, keep: &[String]) {
    for entry in std::fs::read_dir(drivers_dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.contains(".part") || keep.contains(&name) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > std::time::Duration::from_secs(3600));
        if stale && entry.path().is_file() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Default drivers directory: `<cluaiz_home>/bin`, beside `cluaiz` and the GPU packs.
pub fn default_drivers_dir() -> PathBuf {
    cluaiz_core::EnvironmentManager::current().drivers_dir()
}

/// Checks whether a specific sentinel library file exists and is non-empty inside `drivers_dir`.
pub fn is_sentinel_in_drivers_dir(drivers_dir: &Path, sentinel_library: &str) -> bool {
    std::fs::metadata(drivers_dir.join(sentinel_library))
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false)
}

/// Checks whether the platform's cuDNN 9 sentinel library exists and is non-empty inside `drivers_dir`.
pub fn is_cudnn_in_drivers_dir(drivers_dir: &Path, source: &CudnnPlatformSource) -> bool {
    is_sentinel_in_drivers_dir(drivers_dir, &source.sentinel_library)
}

/// Checks whether all sentinel libraries for a CUDA runtime component are present in `drivers_dir`.
pub fn is_component_in_drivers_dir(drivers_dir: &Path, source: &CudaComponentPlatformSource) -> bool {
    !source.sentinel_libraries.is_empty()
        && source.sentinel_libraries.iter().all(|s| is_sentinel_in_drivers_dir(drivers_dir, s))
}

/// Checks whether all sentinel libraries for a CUDA runtime component are available either in
/// `drivers_dir` or on the operating system's dynamic library search path.
pub fn is_component_available(drivers_dir: &Path, source: &CudaComponentPlatformSource) -> bool {
    !source.sentinel_libraries.is_empty()
        && source.sentinel_libraries.iter().all(|sentinel| {
            is_sentinel_in_drivers_dir(drivers_dir, sentinel) || is_sentinel_on_system_path(sentinel)
        })
}

/// The CUDA variant recorded in `cuda_runtime.ready` when the runtime was installed into `drivers_dir`.
pub(super) fn installed_variant(drivers_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(drivers_dir.join("cuda_runtime.ready")).ok()?;
    Some(text.split(':').next()?.trim().to_string())
}

/// Whether one component can be used with the provider's `cuda_variant` (see `own_copy_only`).
pub(super) fn is_component_ready(
    drivers_dir: &Path,
    cuda_variant: &str,
    comp: &CudaComponentManifest,
    source: &CudaComponentPlatformSource,
) -> bool {
    if comp.own_copy_only {
        is_component_in_drivers_dir(drivers_dir, source)
            && installed_variant(drivers_dir).as_deref() == Some(cuda_variant)
    } else {
        is_component_available(drivers_dir, source)
    }
}

/// The variant's components with an entry for this platform. One without an entry is not needed
/// here (only the Linux provider links cuRAND).
pub(super) fn platform_components<'a>(
    v_manifest: &'static CudaVariantManifest,
    key: &'a str,
) -> impl Iterator<Item = (&'static CudaComponentManifest, &'static CudaComponentPlatformSource)> + 'a {
    v_manifest
        .components
        .iter()
        .filter_map(move |comp| comp.platforms.iter().find(|p| p.platform == key).map(|source| (comp, source)))
}

/// Checks whether the full CUDA + cuDNN 9 runtime suite (`cuda_cudart`, `libcublas`, `libcufft`,
/// `libcurand` on Linux, `cudnn`) for the detected CUDA variant is available in `drivers_dir` or on
/// the system path.
pub fn is_cuda_runtime_available_in(drivers_dir: &Path) -> bool {
    let Some(key) = current_platform_key() else {
        return false;
    };
    let cuda_variant = detect_provider_cuda_variant(drivers_dir);
    let Some(v_manifest) = variant_manifest(cuda_variant) else {
        return false;
    };
    platform_components(v_manifest, key)
        .all(|(comp, source)| is_component_ready(drivers_dir, cuda_variant, comp, source))
}

/// Checks whether the platform's cuDNN 9 sentinel library is available either in `drivers_dir` or
/// in the operating system's dynamic library search paths.
pub fn is_cudnn_available_in(drivers_dir: &Path) -> bool {
    is_cuda_runtime_available_in(drivers_dir)
}

pub(super) fn is_sentinel_on_system_path(sentinel_library: &str) -> bool {
    system_library_path(sentinel_library).is_some()
}

/// Where the system has a library: a `PATH` folder on Windows; `LD_LIBRARY_PATH` or a standard
/// library folder elsewhere.
pub(super) fn system_library_path(library: &str) -> Option<PathBuf> {
    let non_empty = |path: &PathBuf| std::fs::metadata(path).map(|m| m.is_file() && m.len() > 0).unwrap_or(false);
    #[cfg(windows)]
    {
        let path_os = std::env::var_os("PATH")?;
        std::env::split_paths(&path_os).map(|dir| dir.join(library)).find(non_empty)
    }
    #[cfg(not(windows))]
    {
        let ld_dirs = std::env::var_os("LD_LIBRARY_PATH")
            .map(|ld_os| std::env::split_paths(&ld_os).collect::<Vec<_>>())
            .unwrap_or_default();
        let std_dirs = ["/usr/local/cuda/lib64", "/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/usr/lib64"];
        ld_dirs
            .into_iter()
            .chain(std_dirs.iter().map(PathBuf::from))
            .map(|dir| dir.join(library))
            .find(non_empty)
    }
}
