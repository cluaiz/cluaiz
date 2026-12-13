use super::*;

/// The libraries to open before the CUDA provider, in the order found. Every file name carries its
/// CUDA major (`libcublas.so.12`, `cublas64_12.dll`) or is cuDNN, which only counts from
/// `drivers_dir` for the provider's variant (see `is_component_ready`), so the list holds nothing of
/// another CUDA major. A library missing from `drivers_dir` is taken from the system by the same
/// versioned name, as a full path. `None` when the variant or platform is unknown.
pub(super) fn runtime_library_paths(drivers_dir: &Path) -> Option<Vec<PathBuf>> {
    let key = current_platform_key()?;
    let cuda_variant = detect_provider_cuda_variant(drivers_dir);
    let v_manifest = variant_manifest(cuda_variant)?;
    let mut paths = Vec::new();
    for (comp, source) in platform_components(v_manifest, key) {
        if !is_component_ready(drivers_dir, cuda_variant, comp, source) {
            continue;
        }
        #[cfg(unix)]
        if comp.component == "cudnn" {
            link_full_version_names(drivers_dir, source, &comp.version);
        }
        let mut own: Vec<PathBuf> = if cfg!(windows) {
            // `cudnn64_9.dll` pulls its `cudnn_*64_9.dll` parts from its own folder when opened by full path
            source
                .sentinel_libraries
                .iter()
                .map(|s| drivers_dir.join(s))
                .filter(|p| p.is_file())
                .collect()
        } else {
            // The versioned duplicates of older installs (`libcudnn.so.9.8.0`) do not end with the extension
            std::fs::read_dir(drivers_dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                    name.starts_with(&source.library_prefix)
                        && name.ends_with(&source.library_extension)
                        && path.is_file()
                })
                .collect()
        };
        if own.is_empty() {
            own.extend(source.sentinel_libraries.iter().filter_map(|s| system_library_path(s)));
        }
        paths.extend(own);
    }
    Some(paths)
}

/// cuDNN 9 on Linux opens its parts by their full version (`libcudnn.so.9` asks for
/// `libcudnn_graph.so.9.13.0`, found through its `$ORIGIN` runpath). Only the short names are kept
/// on disk, so without these links the request misses `drivers_dir`: it fails on a clean machine
/// (CUDNN_STATUS_SUBLIBRARY_LOADING_FAILED) or loads a second, system copy of cuDNN (Run 86,
/// 2026-11-27). Each link points at the short-name file, so it costs no disk space.
#[cfg(unix)]
pub(super) fn link_full_version_names(drivers_dir: &Path, source: &CudaComponentPlatformSource, version: &str) {
    let full: Vec<&str> = version.split('.').take(3).collect();
    let Some(major) = full.first() else { return };
    if full.len() < 3 || !source.library_extension.ends_with(&format!(".{major}")) {
        return;
    }
    let suffix = format!(".{}.{}", full[1], full[2]);
    for entry in std::fs::read_dir(drivers_dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with(&source.library_prefix) || !name.ends_with(&source.library_extension) {
            continue;
        }
        let link = drivers_dir.join(format!("{name}{suffix}"));
        if std::fs::symlink_metadata(&link).is_ok() {
            continue;
        }
        if let Err(err) = std::os::unix::fs::symlink(name, &link) {
            tracing::warn!(?link, %err, "Could not link a cuDNN library under its full version");
        }
    }
}

/// Opens every path with `open`. A library opens only after the ones it links (cuBLAS needs
/// cuBLASLt, cuDNN's parts need its graph library), so the rest are tried again while a pass still
/// opens one. Returns the paths that never opened.
pub(super) fn open_all(mut pending: Vec<PathBuf>, mut open: impl FnMut(&Path) -> bool) -> Vec<PathBuf> {
    loop {
        let before = pending.len();
        pending.retain(|path| !open(path));
        if pending.is_empty() || pending.len() == before {
            return pending;
        }
    }
}

/// Whether the CUDA provider may be registered, as decided by loading the runtime. Not registered
/// when the list is empty or any library does not open: the provider would then resolve it by name,
/// possibly to a system copy of another CUDA major, and end the process.
pub(super) fn runtime_loadable(paths: Option<Vec<PathBuf>>, open: impl FnMut(&Path) -> bool) -> bool {
    match paths {
        Some(paths) if !paths.is_empty() => {
            let failed = open_all(paths, open);
            for path in &failed {
                tracing::warn!(?path, "Could not load a CUDA runtime library; ONNX models run without CUDA");
            }
            failed.is_empty()
        }
        _ => false,
    }
}

/// glibc reads `LD_LIBRARY_PATH` only when the process starts, and Windows looks in the executable's
/// folder before `PATH`, so neither can be trusted to find `drivers_dir` first. The runtime's
/// libraries are loaded here by full path (Linux: globally, so the provider's `libcudnn.so.9`,
/// `libcublasLt.so.12`, ... resolve to them by name; Windows: so the provider's imports find the
/// loaded modules by name) before the first CUDA session. A library already loaded under its name
/// (llama.cpp's CUDA backend loads cuBLAS from the GPU pack) is left alone. The outcome is kept for
/// the life of the process. `false` means: do not register the CUDA provider.
pub(super) fn load_runtime_libraries(drivers_dir: &Path) -> bool {
    static OUTCOME: Mutex<Vec<(PathBuf, bool)>> = Mutex::new(Vec::new());
    let Ok(mut outcome) = OUTCOME.lock() else {
        return false;
    };
    if let Some((_, ok)) = outcome.iter().find(|(dir, _)| dir == drivers_dir) {
        return *ok;
    }
    let ok = runtime_loadable(runtime_library_paths(drivers_dir), open_library_globally);
    outcome.push((drivers_dir.to_path_buf(), ok));
    ok
}

#[cfg(target_os = "linux")]
pub(super) fn open_library_globally(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(name) = path.file_name() else {
        return false;
    };
    let (Ok(name), Ok(full)) = (
        std::ffi::CString::new(name.as_bytes()),
        std::ffi::CString::new(path.as_os_str().as_bytes()),
    ) else {
        return false;
    };
    // SAFETY: both strings are NUL-terminated; the handles are kept for the life of the process
    unsafe {
        !libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD).is_null()
            || !libc::dlopen(full.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL).is_null()
    }
}

#[cfg(windows)]
pub(super) fn open_library_globally(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut std::ffi::c_void, flags: u32) -> *mut std::ffi::c_void;
    }
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x8;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated; the module is kept for the life of the process
    !unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) }.is_null()
}

#[cfg(not(any(target_os = "linux", windows)))]
pub(super) fn open_library_globally(_path: &Path) -> bool {
    true
}

/// Ensures `drivers_dir` is registered on `PATH` (Windows) so `LoadLibrary` inside
/// `onnxruntime_providers_cuda` can resolve `cudart`, `cublas`, `cublasLt`, `cufft`, and `cudnn`,
/// and that the provider libraries sit beside the executable (see `place_providers_beside_executable`).
/// The libraries are also loaded by full path before a CUDA session (`load_runtime_libraries`).
pub fn register_drivers_dir_in_path(drivers_dir: &Path) {
    place_providers_beside_executable(drivers_dir);
    #[cfg(windows)]
    {
        if !drivers_dir.exists() {
            return;
        }
        let current_path = std::env::var_os("PATH").unwrap_or_default();
        if !std::env::split_paths(&current_path).any(|p| p == drivers_dir) {
            let mut new_path = drivers_dir.as_os_str().to_os_string();
            if !current_path.is_empty() {
                new_path.push(";");
                new_path.push(current_path);
            }
            std::env::set_var("PATH", new_path);
        }
    }
    #[cfg(not(windows))]
    let _ = drivers_dir;
}

/// ONNX Runtime loads its CUDA provider only from the folder of the module it is built into (the
/// `cluaiz` executable), never from `PATH`. An installed engine keeps the providers in
/// `drivers_dir` and its executable alone in `bin/`, so CUDA was skipped without an error and ONNX
/// models ran on DirectML. A missing provider is linked (or, across drives, copied) beside the
/// executable; one already there (a development build's own) is left as it is.
pub fn place_providers_beside_executable(drivers_dir: &Path) {
    let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        return;
    };
    if exe_dir == drivers_dir {
        return;
    }
    for name in PROVIDER_FILES {
        let source = drivers_dir.join(name);
        let target = exe_dir.join(name);
        if target.exists() || !source.is_file() {
            continue;
        }
        if std::fs::hard_link(&source, &target).is_ok() {
            continue;
        }
        // A copy is written aside and renamed, so a cut-off copy is never taken for the provider
        let part = exe_dir.join(format!("{name}.part{}", std::process::id()));
        let copied = std::fs::copy(&source, &part).and_then(|_| std::fs::rename(&part, &target));
        if let Err(error) = copied {
            let _ = std::fs::remove_file(&part);
            tracing::warn!(%error, ?target, "Could not place the ONNX CUDA provider beside the executable; ONNX models will not use CUDA");
        }
    }
}
