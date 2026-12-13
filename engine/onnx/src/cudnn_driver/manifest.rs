use super::*;

pub(super) const CUDNN_SOURCES_JSON: &str = include_str!("../data/cudnn_sources.json");

#[derive(Debug, Clone, Deserialize)]
pub struct CudnnManifest {
    pub version: String,
    pub cuda_variant: String,
    pub base_url: String,
    pub platforms: Vec<CudnnPlatformSource>,
    #[serde(default)]
    pub cuda_variants: Vec<CudaVariantManifest>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CudnnPlatformSource {
    pub platform: String,
    pub relative_path: String,
    pub bytes: u64,
    pub sha256: String,
    pub sentinel_library: String,
    pub library_prefix: String,
    pub library_extension: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CudaVariantManifest {
    pub cuda_variant: String,
    pub cuda_version: String,
    pub cudnn_version: String,
    pub components: Vec<CudaComponentManifest>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CudaComponentManifest {
    pub component: String,
    pub version: String,
    pub base_url: String,
    /// cuDNN's file names do not say which CUDA major it was built for, so a copy elsewhere on the
    /// system can need another cuBLAS than the provider loads (a CUDA 13 cuDNN with the CUDA 12
    /// provider aborted the process). Such a component counts only from `drivers_dir`, installed
    /// there for the provider's variant.
    #[serde(default)]
    pub own_copy_only: bool,
    pub platforms: Vec<CudaComponentPlatformSource>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CudaComponentPlatformSource {
    pub platform: String,
    pub relative_path: String,
    pub bytes: u64,
    pub sha256: String,
    pub sentinel_libraries: Vec<String>,
    pub library_prefix: String,
    pub library_extension: String,
}

/// Returns the parsed `data/cudnn_sources.json` manifest.
pub fn manifest() -> Option<&'static CudnnManifest> {
    static MANIFEST: OnceLock<Option<CudnnManifest>> = OnceLock::new();
    MANIFEST
        .get_or_init(|| match serde_json::from_str(CUDNN_SOURCES_JSON) {
            Ok(parsed) => Some(parsed),
            Err(error) => {
                tracing::error!(%error, "cudnn_sources.json failed to parse");
                None
            }
        })
        .as_ref()
}

/// Maps the current compilation target to a platform entry in `cudnn_sources.json`.
pub fn current_platform_key() -> Option<&'static str> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return Some("windows-x86_64");
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return Some("linux-x86_64");
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    return Some("linux-aarch64");
    #[allow(unreachable_code)]
    None
}

/// Resolves the legacy single-archive `CudnnPlatformSource` for a given platform key.
pub fn platform_source(platform_key: &str) -> Option<&'static CudnnPlatformSource> {
    manifest()?.platforms.iter().find(|entry| entry.platform == platform_key)
}

/// Resolves the `CudaVariantManifest` for `"cuda12"` or `"cuda13"`.
pub fn variant_manifest(cuda_variant: &str) -> Option<&'static CudaVariantManifest> {
    manifest()?.cuda_variants.iter().find(|v| v.cuda_variant == cuda_variant)
}
