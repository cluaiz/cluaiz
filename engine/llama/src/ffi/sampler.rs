//! llama.cpp's sampler calls with their exceptions as errors (`sampler_bridge.cpp`): a grammar that is given
//! a token it does not take ends the request, not the process.

use super::llama_cpp::{cluaiz_logits_ith, LlamaTokenDataArray};
use anyhow::{bail, Result};
use std::ffi::{c_char, c_void, CStr, CString};

unsafe extern "C" {
    fn cluaiz_sampler_apply(smpl: *mut c_void, cur_p: *mut LlamaTokenDataArray, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_sampler_accept(smpl: *mut c_void, token: i32, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_sampler_sample(smpl: *mut c_void, ctx: *mut c_void, idx: i32, token: *mut i32, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_sampler_takes(grammar: *const c_void, vocab: *const c_void, text: *const c_char) -> bool;
}

/// Runs one bridge call; its message becomes the error
fn checked(call: impl FnOnce(*mut c_char, usize) -> bool) -> Result<()> {
    let mut message = [0u8; 512];
    if call(message.as_mut_ptr().cast(), message.len()) {
        return Ok(());
    }
    let text = CStr::from_bytes_until_nul(&message).map(|m| m.to_string_lossy().into_owned()).unwrap_or_default();
    bail!("The answer was stopped: llama.cpp could not take its next token ({text})");
}

/// # Safety
/// `smpl` is a live sampler of this generation thread; `cur_p` points to live candidates.
pub unsafe fn apply(smpl: *mut c_void, cur_p: &mut LlamaTokenDataArray) -> Result<()> {
    // SAFETY: caller guarantees the sampler; the buffer lives for the call
    checked(|error, size| unsafe { cluaiz_sampler_apply(smpl, cur_p, error, size) })
}

/// # Safety
/// `smpl` is a live sampler of this generation thread.
pub unsafe fn accept(smpl: *mut c_void, token: i32) -> Result<()> {
    // SAFETY: caller guarantees the sampler; the buffer lives for the call
    checked(|error, size| unsafe { cluaiz_sampler_accept(smpl, token, error, size) })
}

/// The logits of row `idx`; null when the row has none. This waits for the decode, and a GPU that was lost
/// during it is noticed here
///
/// # Safety
/// `ctx` is a live context of this generation thread; the pointer is valid until its next decode.
pub unsafe fn logits(ctx: *mut c_void, idx: i32) -> Result<*mut f32> {
    let mut out = std::ptr::null_mut();
    // SAFETY: caller guarantees the context; the buffer lives for the call
    checked(|error, size| unsafe { cluaiz_logits_ith(ctx, idx, &mut out, error, size) })?;
    Ok(out)
}

/// llama.cpp's own sampling from row `idx`: apply, pick and accept
///
/// # Safety
/// `smpl` is a live sampler chain of this generation thread; row `idx` of `ctx` holds logits.
pub unsafe fn sample(smpl: *mut c_void, ctx: *mut c_void, idx: i32) -> Result<i32> {
    let mut token = -1;
    // SAFETY: caller guarantees the handles; the buffer lives for the call
    checked(|error, size| unsafe { cluaiz_sampler_sample(smpl, ctx, idx, &mut token, error, size) })?;
    Ok(token)
}

/// Whether the grammar takes all of `text` where it stands now (it does not move)
///
/// # Safety
/// `grammar` is a live grammar sampler of `vocab`'s model, used by this generation thread only.
pub unsafe fn takes(grammar: *const c_void, vocab: *const c_void, text: &str) -> bool {
    // SAFETY: caller guarantees the handles; the string lives for the call
    CString::new(text).is_ok_and(|text| unsafe { cluaiz_sampler_takes(grammar, vocab, text.as_ptr()) })
}
