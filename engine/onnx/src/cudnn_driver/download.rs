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
