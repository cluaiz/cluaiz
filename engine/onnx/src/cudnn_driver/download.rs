use super::*;

/// Synchronous setup-time provisioning entry point invoked during `Bootstrapper::sync_neural_stack`,
/// `Calibrate`, and `DevSync`. Downloads and verifies all missing CUDA + cuDNN 9 runtime archives
/// when an NVIDIA GPU is present.
pub fn provision_cuda_runtime_at_setup() -> Result<bool> {
    let hw = cluaiz_hw::HardwareProber::current();
    let has_nvidia = hw.gpus.iter().any(|g| g.vendor.to_uppercase().contains("NVIDIA"));
    let drivers_dir = default_drivers_dir();
    let ready = ensure_cuda_runtime_ready(&drivers_dir, has_nvidia)?;
    if ready {
        register_drivers_dir_in_path(&drivers_dir);
    }
    Ok(ready)
}

/// Alias preserved for callers expecting `ensure_cudnn_ready_default`.
pub fn ensure_cudnn_ready_default() -> Result<bool> {
    provision_cuda_runtime_at_setup()
}

/// Non-blocking model-load readiness check.
///
/// - If all required CUDA + cuDNN 9 runtime libraries are already present on disk, registers
///   `drivers_dir` on `PATH` and immediately returns `true`.
/// - If any library is missing, never blocks the calling model load or inference request: spawns a
///   single background provisioning thread (if an NVIDIA GPU is present) and immediately returns
///   `false` so the caller falls back to CPU/DirectML without delay.
pub fn is_cuda_runtime_ready_or_spawn_background() -> bool {
    static BACKGROUND_PROVISION_SPAWNED: AtomicBool = AtomicBool::new(false);

    let drivers_dir = default_drivers_dir();
    if is_cuda_runtime_available_in(&drivers_dir) {
        register_drivers_dir_in_path(&drivers_dir);
        return load_runtime_libraries(&drivers_dir);
    }

    let hw = cluaiz_hw::HardwareProber::current();
    let has_nvidia = hw.gpus.iter().any(|g| g.vendor.to_uppercase().contains("NVIDIA"));
    if !has_nvidia {
        return false;
    }

    if BACKGROUND_PROVISION_SPAWNED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        tracing::info!(
            drivers_dir = ?drivers_dir,
            "CUDA/cuDNN 9 runtime libraries not yet present; spawning background provisioning thread and using CPU/DirectML for the current session"
        );
        let _ = std::thread::Builder::new()
            .name("cluaiz-cuda-driver-bg".to_string())
            .spawn(move || {
                if let Err(error) = provision_cuda_runtime_at_setup() {
                    tracing::warn!(%error, "Background CUDA/cuDNN 9 runtime provisioning did not complete");
                }
            });
    }

    false
}

/// Provisions all missing CUDA + cuDNN 9 runtime components (`cuda_cudart`, `libcublas`,
/// `libcufft`, `cudnn`) for the detected CUDA variant (`cuda12` or `cuda13`) into `drivers_dir`.
pub fn ensure_cuda_runtime_ready(drivers_dir: &Path, has_nvidia_gpu: bool) -> Result<bool> {
    if !has_nvidia_gpu {
        return Ok(false);
    }
    let Some(key) = current_platform_key() else {
        return Ok(false);
    };
    sync_ort_provider_binaries_to_drivers_dir(drivers_dir);
    let cuda_variant = detect_provider_cuda_variant(drivers_dir);
    let Some(v_manifest) = variant_manifest(cuda_variant) else {
        bail!("CUDA variant manifest '{}' is unavailable", cuda_variant);
    };

    if is_cuda_runtime_available_in(drivers_dir) {
        return Ok(true);
    }

    if std::env::var("CLUAIZ_DISABLE_CUDNN_AUTODOWNLOAD")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        tracing::info!("Skipping automatic CUDA/cuDNN 9 download because CLUAIZ_DISABLE_CUDNN_AUTODOWNLOAD is set");
        return Ok(false);
    }

    std::fs::create_dir_all(drivers_dir)
        .with_context(|| format!("failed to create drivers directory {:?}", drivers_dir))?;
    let archive_name = |comp: &CudaComponentManifest, source: &CudaComponentPlatformSource| {
        let ext = if source.relative_path.ends_with(".zip") { "zip" } else { "tar.xz" };
        format!("{}-{}-{}.part.{}", comp.component, comp.version, cuda_variant, ext)
    };
    let keep: Vec<String> = platform_components(v_manifest, key).map(|(comp, source)| archive_name(comp, source)).collect();
    // One process installs at a time (a server and `cluaiz calibrate` share the folder and the
    // archives); the other uses CPU/DirectML until the libraries are there
    let lock = File::create(drivers_dir.join("cuda_download.lock")).with_context(|| format!("failed to create the lock in {:?}", drivers_dir))?;
    if lock.try_lock().is_err() {
        tracing::info!("Another process is installing the CUDA/cuDNN 9 runtime libraries");
        return Ok(false);
    }
    remove_stale_downloads(drivers_dir, &keep);

    for (comp, source) in platform_components(v_manifest, key) {
        if is_component_ready(drivers_dir, cuda_variant, comp, source) {
            continue;
        }

        let url = format!("{}{}", comp.base_url, source.relative_path);
        let archive_ext = if source.relative_path.ends_with(".zip") { "zip" } else { "tar.xz" };
        // The same name in every run, so a download cut off by a restart continues from there
        let part_archive = drivers_dir.join(archive_name(comp, source));

        let mb = source.bytes as f64 / (1024.0 * 1024.0);
        eprintln!(
            "  ⬇️  [Cluaiz CUDA Setup] Downloading NVIDIA {} v{} ({}, {:.1} MB)...",
            comp.component, comp.version, cuda_variant, mb
        );
        tracing::info!(
            component = %comp.component,
            version = %comp.version,
            cuda_variant = %cuda_variant,
            platform = %source.platform,
            bytes = source.bytes,
            "Downloading NVIDIA runtime archive for ONNX CUDA Execution Provider"
        );

        download_to_file(&url, &part_archive, source.bytes)?;
        if let Err(error) = verify_archive_file(&part_archive, source.bytes, &source.sha256) {
            // Bad bytes do not get better by continuing: the next run starts over
            let _ = std::fs::remove_file(&part_archive);
            return Err(error);
        }
        if archive_ext == "zip" {
            extract_component_from_zip(&part_archive, drivers_dir, source)?;
        } else {
            extract_component_from_tar_xz(&part_archive, drivers_dir, source)?;
        }
        let _ = std::fs::remove_file(&part_archive);

        if !is_component_in_drivers_dir(drivers_dir, source) {
            bail!(
                "component '{}' extracted but sentinel libraries {:?} were not found in {:?}",
                comp.component,
                source.sentinel_libraries,
                drivers_dir
            );
        }
        eprintln!(
            "  ✅  [Cluaiz CUDA Setup] Installed {} v{} into {:?}",
            comp.component, comp.version, drivers_dir
        );
    }

    let _ = std::fs::write(
        drivers_dir.join("cuda_runtime.ready"),
        format!("{}:{}", v_manifest.cuda_variant, v_manifest.cuda_version),
    );
    tracing::info!(
        cuda_variant = %v_manifest.cuda_variant,
        cuda_version = %v_manifest.cuda_version,
        cudnn_version = %v_manifest.cudnn_version,
        drivers_dir = ?drivers_dir,
        "NVIDIA CUDA and cuDNN 9 runtime libraries installed into engine drivers directory"
    );
    Ok(true)
}

/// Alias preserved for callers and tests invoking `ensure_cudnn_ready`.
pub fn ensure_cudnn_ready(drivers_dir: &Path, has_nvidia_gpu: bool) -> Result<bool> {
    ensure_cuda_runtime_ready(drivers_dir, has_nvidia_gpu)
}

/// Tries per run before the download gives up (what arrived stays for the next run)
pub(super) const DOWNLOAD_TRIES: u32 = 4;

/// Downloads `url` to `dest`, continuing from the bytes already there, from an earlier try or an
/// earlier run. A failure leaves them for the next run.
pub(super) fn download_to_file(url: &str, dest: &Path, expected_bytes: u64) -> Result<()> {
    let mut last = None;
    for attempt in 0..DOWNLOAD_TRIES {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(1 << attempt));
        }
        match download_attempt(url, dest, expected_bytes) {
            Ok(()) => return Ok(()),
            Err(error) => {
                tracing::warn!(%error, attempt, "CUDA runtime download interrupted");
                last = Some(error);
            }
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("download of {url} did not run")))
}

pub(super) fn download_attempt(url: &str, dest: &Path, expected_bytes: u64) -> Result<()> {
    let mut have = std::fs::metadata(dest).map_or(0, |m| m.len());
    if have > expected_bytes {
        std::fs::remove_file(dest)?;
        have = 0;
    }
    if have == expected_bytes && have > 0 {
        return Ok(());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(1800))
        .user_agent("Cluaiz-Engine")
        .build()?;
    let mut request = client.get(url);
    if have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let response = request.send().with_context(|| format!("GET {url} failed"))?;
    // The server does not take the range: what is there is of no use
    if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        std::fs::remove_file(dest)?;
        bail!("the server refused to continue {url}; starting over");
    }
    let response = response.error_for_status()?;
    let resumed = have > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    if resumed {
        tracing::info!(have, expected_bytes, "Continuing the CUDA runtime download");
    } else {
        have = 0;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(dest)
        .with_context(|| format!("failed to open temporary archive {:?}", dest))?;
    let mut writer = BufWriter::new(file);
    let mut reader = response.take(expected_bytes - have + 1);
    let copied = std::io::copy(&mut reader, &mut writer);
    writer.flush()?;
    let copied = copied.with_context(|| format!("failed while streaming download from {url}"))?;
    if have + copied != expected_bytes {
        bail!("downloaded size mismatch for {url}: expected {expected_bytes} bytes, got {}", have + copied);
    }
    Ok(())
}

/// Verifies that an archive on disk matches both the pinned byte count and SHA-256 digest.
pub fn verify_archive_file(path: &Path, expected_bytes: u64, expected_sha256: &str) -> Result<()> {
    let meta = std::fs::metadata(path).with_context(|| format!("failed to stat archive {:?}", path))?;
    if meta.len() != expected_bytes {
        bail!("archive byte size mismatch: expected {expected_bytes}, got {}", meta.len());
    }
    let mut reader = BufReader::new(File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual_sha = format!("{:x}", hasher.finalize());
    if !actual_sha.eq_ignore_ascii_case(expected_sha256) {
        bail!("SHA-256 mismatch for {:?}: expected {}, got {}", path, expected_sha256, actual_sha);
    }
    Ok(())
}

/// Extracts matching runtime shared libraries from a verified ZIP archive into `drivers_dir`.
pub fn extract_component_from_zip(
    archive_path: &Path,
    drivers_dir: &Path,
    source: &CudaComponentPlatformSource,
) -> Result<usize> {
    extract_libraries_from_zip(archive_path, drivers_dir, &source.library_prefix, &source.library_extension)
}

/// Extracts matching cuDNN runtime shared libraries from a verified ZIP archive into `drivers_dir`.
pub fn extract_cudnn_from_zip(
    archive_path: &Path,
    drivers_dir: &Path,
    source: &CudnnPlatformSource,
) -> Result<usize> {
    extract_libraries_from_zip(archive_path, drivers_dir, &source.library_prefix, &source.library_extension)
}

pub(super) fn extract_libraries_from_zip(
    archive_path: &Path,
    drivers_dir: &Path,
    library_prefix: &str,
    library_extension: &str,
) -> Result<usize> {
    let file = File::open(archive_path)?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file))
        .with_context(|| format!("failed to open ZIP archive {:?}", archive_path))?;
    std::fs::create_dir_all(drivers_dir)?;

    let mut extracted_count = 0usize;
    for idx in 0..zip.len() {
        let mut entry = zip.by_index(idx)?;
        if !entry.is_file() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let Some(file_name) = enclosed.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let in_bin_or_lib = enclosed.components().any(|c| {
            let s = c.as_os_str().to_string_lossy();
            s.eq_ignore_ascii_case("bin") || s.eq_ignore_ascii_case("lib")
        });
        if !in_bin_or_lib || !file_name.starts_with(library_prefix) || !file_name.contains(library_extension) {
            continue;
        }

        let target_path = drivers_dir.join(file_name);
        let part_path = drivers_dir.join(format!("{file_name}.part{}", std::process::id()));
        {
            let mut out = BufWriter::new(File::create(&part_path)?);
            std::io::copy(&mut entry, &mut out)?;
            out.flush()?;
        }
        if let Err(err) = std::fs::rename(&part_path, &target_path) {
            let _ = std::fs::remove_file(&part_path);
            return Err(err).with_context(|| format!("failed to place {:?}", target_path));
        }
        extracted_count += 1;
    }

    if extracted_count == 0 {
        bail!("no runtime libraries matching prefix '{}' found inside {:?}", library_prefix, archive_path);
    }
    Ok(extracted_count)
}

pub(super) fn extract_component_from_tar_xz(
    archive_path: &Path,
    drivers_dir: &Path,
    source: &CudaComponentPlatformSource,
) -> Result<usize> {
    let temp_extract = drivers_dir.join(format!("cuda-extract-{}", std::process::id()));
    std::fs::create_dir_all(&temp_extract)?;

    let status = std::process::Command::new("tar")
        .arg("-xJf")
        .arg(archive_path)
        .arg("-C")
        .arg(&temp_extract)
        .status()
        .context("failed to invoke system 'tar' to extract CUDA/cuDNN .tar.xz archive")?;

    if !status.success() {
        let _ = std::fs::remove_dir_all(&temp_extract);
        bail!("tar exited with non-zero status: {status}");
    }

    let mut extracted_count = 0usize;
    let mut stack = vec![temp_extract.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                stack.push(path);
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            // Only the names the loader asks for (`libcudnn.so.9`): the archives also hold each
            // library under its full version (`libcudnn.so.9.8.0`), which doubled the ~2 GB on disk
            if !file_name.starts_with(&source.library_prefix) || !file_name.ends_with(&source.library_extension) {
                continue;
            }
            if let Ok(meta) = std::fs::metadata(&path) {
                if meta.is_file() && meta.len() > 0 {
                    let target = drivers_dir.join(file_name);
                    std::fs::copy(&path, &target)
                        .with_context(|| format!("failed to copy {:?} to {:?}", path, target))?;
                    extracted_count += 1;
                }
            }
        }
    }

    let _ = std::fs::remove_dir_all(&temp_extract);
    if extracted_count == 0 {
        bail!("no shared libraries matching prefix '{}' found in {:?}", source.library_prefix, archive_path);
    }
    Ok(extracted_count)
}
