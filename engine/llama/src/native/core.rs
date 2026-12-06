use crate::ffi::llama_cpp::{self, LlamaContextParams, LlamaModelParams};
use cluaiz_models::types::StructuralDNA;
use std::ffi::CString;
use std::os::raw::c_char;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tracing::{info, warn};

pub struct NativeLlama {
    pub model_ptr: *mut std::ffi::c_void,
    pub ctx_ptr: *mut std::ffi::c_void,
    pub interrupt_signal: Arc<AtomicBool>,
    /// Context tokens of one slot (what one request may use): the context divided by `n_slots`, as
    /// llama.cpp divides a non-unified KV among its sequences (`n_ctx_seq`)
    pub n_ctx: u32,
    /// KV sequences the context holds (llama.cpp `n_seq_max`, the `serving.slots` setting)
    pub n_slots: u32,
    pub n_batch: u32,
    pub kv_cache_quantization_mode: u8,
    pub context_shifting_mode: u8,
    pub speculative_decoding_mode: u8,
    pub moe_controller: Option<Arc<std::sync::Mutex<()>>>,
    /// n_gpu_layers the model really loaded with (differs from the request when a load fallback ran)
    pub n_gpu_layers_loaded: i32,
    /// Some weights stay in RAM while a GPU computes large batches for them (op offload): prefill then
    /// avoids a small last chunk, which llama.cpp would compute on the CPU (`prompt_chunk_lens`)
    pub weights_in_ram_with_gpu: bool,
    /// Chat templates parsed once at load (null if llama.cpp could not parse them); freed before the model
    chat_templates: *mut std::ffi::c_void,
    /// The custom template the parsed handle was built from (`dna.chat_template` at load)
    chat_templates_src: Option<String>,
    /// The same templates parsed for native tool calls, on the first request with tools
    /// (with the template they were built from); freed before the model
    chat_tools: Option<(Option<String>, crate::ffi::chat::ChatTools)>,
    /// What each slot keeps of its own requests (checkpoints, last reports), one per KV sequence
    pub slots: Vec<crate::native::slot::Slot>,
    /// KV of earlier prompts in RAM (llama-server `--cache-ram`, `prompt_cache.rs`)
    pub prompt_cache: crate::native::prompt_cache::PromptCache,
    /// Positions in the KV can be moved (not with quantized keys, see `keys_can_shift`)
    pub keys_can_shift: bool,
    /// llama.cpp's MTP drafter over the model's NextN layers (MTP asked for and a model that has
    /// them); freed before the context
    pub mtp: Option<crate::native::speculative::MtpDrafter>,
    /// Stop drafting in an answer where MTP is slower than plain decoding (Auto; see `stream/mtp_guard.rs`)
    pub mtp_guard: bool,
    /// Decode speed (tokens per second) of the last answer long enough to measure; Auto effort
    /// turns it into a thinking ceiling (`ThinkingBudget::limit`). None until the first such answer.
    pub decode_per_second: Option<f64>,
    /// Cap of the fork's MoE expert prefetch for this context (0 = off); see `set_moe_prefetch`
    moe_prefetch_bytes: usize,
}

/// Context tokens of one slot. One slot: the requested context, as before slots existed. More: what
/// llama.cpp gave each sequence (`llama_n_ctx_seq`: an equal part of a non-unified KV, padded to 256).
///
/// # Safety
/// `ctx` is a live context.
pub(crate) unsafe fn slot_context(ctx: *mut std::ffi::c_void, n_ctx: u32, n_seq_max: u32) -> u32 {
    if n_seq_max <= 1 {
        n_ctx
    } else {
        llama_cpp::llama_n_ctx_seq(ctx)
    }
}

/// The request does not fit the context (llama-server's `exceed_context_size_error`). It is raised
/// before the KV cache is touched, so the cache stays valid for the next request.
#[derive(Debug)]
pub struct ContextExceeded(pub String);

impl std::fmt::Display for ContextExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ContextExceeded {}

/// What the context rules did in one generation (sent to the client in the engine report).
/// Token counts are the model's own; names follow llama-server where it has one.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ContextReport {
    pub n_ctx: usize,
    /// Prompt tokens after fitting, cached or not
    pub prompt_tokens: usize,
    /// Prompt tokens reused from the KV cache instead of being processed again
    pub cache_n: usize,
    /// Oldest messages dropped before the request so it fits, and the tokens they held
    pub dropped_messages: usize,
    pub dropped_tokens: usize,
    /// Tokens removed by context shifts while answering
    pub shifted_tokens: usize,
    /// Tokens in the context when generation ended (prompt + answer)
    pub n_tokens: usize,
    /// The context limit cut the history or the answer (llama-server `truncated`)
    pub truncated: bool,
    /// "eos" = the model ended, "limit" = max_tokens or the context ended it, "cancel", "error"
    pub stop: &'static str,
    /// How the KV cache was matched: "prefix" (only the common prefix is kept) or "chunk"
    /// (llama-server `--cache-reuse`: shared chunks after it are moved too)
    pub kv_reuse: &'static str,
    /// Prompt tokens kept by moving shared chunks (part of `cache_n`)
    pub reused_chunk_tokens: usize,
    /// Prompt tokens processed for this request (`prompt_tokens - cache_n`)
    pub processed_tokens: usize,
    /// Why they were processed: "cold" (nothing cached), "append" (the prompt continues the
    /// cache), "edit" (the prompt differs inside the cache from `edit_at`), "history_drop" (old
    /// turns dropped to fit), "shift" (a continuation shifted the context), "restart" (the cache
    /// could not be cut at the change: sliding-window or recurrent memory), "media"
    pub cause: &'static str,
    /// First prompt position that differs from the cache (causes "edit" and "restart")
    pub edit_at: Option<usize>,
    /// Messages the chat template did not show (indexes; see `missing_messages`)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub template_dropped: Vec<usize>,
    /// The rendered prompt, when the request asked for it (`return_prompt`, for template tests)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// MTP guesses in this answer, when MTP drafted (none = MTP not used)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtp: Option<MtpReport>,
}

/// MTP speculative decoding in one answer: tokens the drafter guessed and the target kept
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct MtpReport {
    pub drafted: u64,
    pub accepted: u64,
    /// The guard stopped drafting in this answer (MTP was slower than plain decoding here)
    pub stopped: bool,
    /// Tokens/s measured by the guard: plain decoding (its first tokens) and while drafting
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plain_tps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drafting_tps: Option<f64>,
}

impl ContextReport {
    /// OpenAI `finish_reason`
    pub fn finish_reason(&self) -> &'static str {
        if self.stop == "limit" {
            "length"
        } else {
            "stop"
        }
    }
}

/// What the thinking budget did in one generation (sent to the client in the engine report).
#[derive(Debug, Clone, serde::Serialize)]
pub struct ThinkingReport {
    /// Effort asked for (auto, low, ..., or a number)
    pub effort: cluaiz_core::ThinkingBudget,
    /// Tokens thinking was allowed after the room limit
    pub budget_tokens: usize,
    /// The asked budget did not fit the context and was lowered so the answer fits
    pub capped: bool,
    /// Thinking tokens the model used
    pub used_tokens: usize,
    /// "model" = the model ended it, "budget" / "skip" = the engine closed it, "closed" = the
    /// model ended its answer with thinking still open and the engine closed it so it answers
    pub ended_by: &'static str,
}

/// Timings of the last generation, measured by llama.cpp itself (the numbers llama-cli and
/// llama-server print). Field names match llama-server's `timings` object.
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct GenerationTimings {
    /// Prompt tokens processed (tokens reused from the KV cache are not counted)
    pub prompt_n: i32,
    pub prompt_ms: f64,
    pub prompt_per_second: f64,
    /// Tokens generated one by one
    pub predicted_n: i32,
    pub predicted_ms: f64,
    pub predicted_per_second: f64,
}

unsafe extern "C" {
    /// The C library's rand(): llama-bench draws its random tokens from it (`NativeLlama::bench`)
    #[link_name = "rand"]
    fn c_rand() -> std::ffi::c_int;
}

/// llama.cpp's op-offload size: a micro-batch smaller than this runs on the CPU for layers kept in RAM
/// (`GGML_OP_OFFLOAD_MIN_BATCH`, 32 in every GPU backend)
fn op_offload_min_batch() -> usize {
    static MIN: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MIN.get_or_init(|| {
        std::env::var("GGML_OP_OFFLOAD_MIN_BATCH").ok().and_then(|v| v.parse().ok()).unwrap_or(32)
    })
}

/// Lengths of the llama_decode calls that prefill `n_tokens`, each at most `max`: full chunks like
/// llama.cpp, except that a tail below `min_batch` (the op-offload size; 0 = never) is evened out with
/// the chunk before it (512 + 10 -> 261 + 261), so layers in RAM do not compute the tail slowly on the
/// CPU. A larger tail stays as it is: on a Tesla T4 one chunk of 512 was 7-22% faster than two of 272.
/// Never empty and never a 0 length when `n_tokens` > 0.
pub fn prompt_chunk_lens(n_tokens: usize, max: usize, min_batch: usize) -> Vec<usize> {
    let max = max.max(1);
    let mut lens = vec![max; n_tokens / max];
    let tail = n_tokens % max;
    if tail > 0 {
        lens.push(tail);
    }
    if lens.is_empty() {
        lens.push(1);
    }
    if lens.len() >= 2 && tail > 0 && tail < min_batch && max + tail >= 2 * min_batch {
        lens.truncate(lens.len() - 2);
        let pair = max + tail;
        lens.push(pair.div_ceil(2));
        lens.push(pair / 2);
    }
    lens
}

impl NativeLlama {
    /// Parsed chat templates when `custom_template` is the one they were built from, else null
    /// (the caller then renders with a one-off parse, the previous behaviour).
    /// The templates for native tool calls, parsed once per template
    pub fn chat_tools_for(&mut self, custom_template: Option<&str>) -> Option<&crate::ffi::chat::ChatTools> {
        let stale = self.chat_tools.as_ref().is_none_or(|(src, _)| src.as_deref() != custom_template);
        if stale {
            self.chat_tools = crate::ffi::chat::ChatTools::new(self.model_ptr, custom_template)
                .map(|tools| (custom_template.map(str::to_string), tools));
        }
        self.chat_tools.as_ref().map(|(_, tools)| tools)
    }

    /// The tool templates `chat_tools_for` parsed for this template, if any
    pub fn chat_tools(&self, custom_template: Option<&str>) -> Option<&crate::ffi::chat::ChatTools> {
        self.chat_tools.as_ref().filter(|(src, _)| src.as_deref() == custom_template).map(|(_, tools)| tools)
    }

    pub fn chat_templates_for(&self, custom_template: Option<&str>) -> *const std::ffi::c_void {
        if custom_template == self.chat_templates_src.as_deref() {
            self.chat_templates
        } else {
            std::ptr::null()
        }
    }

    /// Chunk lengths for prefilling `n_tokens`: at most one micro-batch (and one batch, and `cap`) each.
    /// Full chunks like llama.cpp; a small tail is evened out only when weights in RAM would compute it
    /// on the CPU. Fully on the GPU, or with no GPU, one large chunk is the faster one.
    pub fn prompt_chunk_lens(&self, n_tokens: usize, cap: usize) -> Vec<usize> {
        let n_ubatch = unsafe { llama_cpp::llama_n_ubatch(self.ctx_ptr) };
        let min_batch = if self.weights_in_ram_with_gpu { op_offload_min_batch() } else { 0 };
        prompt_chunk_lens(n_tokens, (n_ubatch.min(self.n_batch) as usize).min(cap), min_batch)
    }

    /// Prompt tokens processed after a sliding-window checkpoint. llama-server keeps 4 (`CHECKPOINT_TAIL`);
    /// with weights in RAM a chunk that small is computed on the CPU (Gemma 4 31B split on a T4: 94 t/s
    /// prompt against llama.cpp's 115), so the tail is the op-offload size there: a few more tokens to
    /// process again on the next turn, and 544 tokens are cut 512 + 32 like llama.cpp.
    pub fn checkpoint_tail(&self) -> usize {
        let tail = crate::native::context::CHECKPOINT_TAIL;
        if self.weights_in_ram_with_gpu {
            tail.max(op_offload_min_batch())
        } else {
            tail
        }
    }

    /// Starts a new timing window for a generation in slot `seq`
    pub fn reset_timings(&mut self, seq: i32) {
        self.slot_mut(seq).mtp_timings = None;
        unsafe { llama_cpp::llama_perf_context_reset(self.ctx_ptr) }
    }

    /// (description, size in bytes, parameter count) as llama.cpp reports them, like llama-bench's
    /// "model", "size" and "params" columns.
    pub fn describe(&self) -> (String, u64, u64) {
        unsafe {
            let mut buf = vec![0u8; 256];
            let n = llama_cpp::llama_model_desc(self.model_ptr, buf.as_mut_ptr() as *mut c_char, buf.len());
            buf.truncate(n.clamp(0, 255) as usize);
            (
                String::from_utf8_lossy(&buf).into_owned(),
                llama_cpp::llama_model_size(self.model_ptr),
                llama_cpp::llama_model_n_params(self.model_ptr),
            )
        }
    }

    /// llama-bench's test on this context: one warmup, then `reps` runs of `n_prompt` random tokens
    /// decoded in `n_batch` chunks followed by `n_gen` single-token decodes, the memory cleared
    /// before each run. Returns the wall time of each run in nanoseconds (same clock window as llama-bench).
    pub fn bench(&mut self, n_prompt: usize, n_gen: usize, reps: usize) -> anyhow::Result<Vec<u64>> {
        // The benchmark replaces the KV: no checkpoint of a chat stays valid
        self.slots.iter_mut().for_each(|s| s.checkpoints.clear());
        if n_prompt + n_gen > self.n_ctx as usize {
            return Err(anyhow::anyhow!(
                "{} prompt + {} generated tokens do not fit the context of {} tokens", n_prompt, n_gen, self.n_ctx
            ));
        }
        unsafe {
            let vocab = llama_cpp::llama_model_get_vocab(self.model_ptr);
            let n_vocab = llama_cpp::llama_vocab_n_tokens(vocab).max(1) as u64;
            let bos = llama_cpp::llama_vocab_get_add_bos(vocab).then(|| llama_cpp::llama_vocab_bos(vocab));
            // The same random tokens as llama-bench: the C library's rand(), unseeded (llama-bench calls
            // std::rand() without srand). On a model read from the disk the tokens decide which experts
            // are read, so another stream reads other bytes: measured 2026-11-24, Qwen3.6-35B-A3B on an L4 with
            // the experts read from the SSD, an own xorshift stream gave 45.3 / 91.0 t/s at pp512 /
            // pp2048 against 49.0 / 95.6 with this one, same binary otherwise
            let random_token = || (c_rand().max(0) as u64 % n_vocab) as i32;
            let ctx = self.ctx_ptr;
            let n_batch = self.n_batch.max(1) as usize;
            let decode = |tokens: &mut [i32]| -> anyhow::Result<()> {
                let batch = llama_cpp::llama_batch_get_one(tokens.as_mut_ptr(), tokens.len() as i32);
                match llama_cpp::llama_decode(ctx, batch) {
                    0 => Ok(()),
                    rc => Err(anyhow::anyhow!("llama_decode failed with code {}", rc)),
                }
            };
            let run = |n_prompt: usize, n_gen: usize| -> anyhow::Result<()> {
                let mut done = 0;
                while done < n_prompt {
                    let n = n_batch.min(n_prompt - done);
                    // as llama-bench draws them: the BOS slot takes no random number
                    let tokens_first = match bos {
                        Some(b) if done == 0 => Some(b),
                        _ => None,
                    };
                    let mut tokens: Vec<i32> = Vec::with_capacity(n);
                    tokens.extend(tokens_first);
                    while tokens.len() < n {
                        tokens.push(random_token());
                    }
                    decode(&mut tokens)?;
                    done += n;
                }
                if n_prompt > 0 {
                    llama_cpp::llama_synchronize(ctx);
                }
                // a prompt-only run draws no generation token (llama-bench runs no generation there)
                if n_gen == 0 {
                    return Ok(());
                }
                let mut token = bos.unwrap_or_else(|| random_token());
                for _ in 0..n_gen {
                    decode(std::slice::from_mut(&mut token))?;
                    llama_cpp::llama_synchronize(ctx);
                    token = random_token();
                }
                Ok(())
            };
            let mem = llama_cpp::llama_get_memory(ctx);
            // Warmup as llama-bench does it: the whole prompt, then one generated token. A shorter
            // warmup leaves the first measured prompt run cold (weights not yet paged in, kernels
            // not yet compiled for the full batch)
            llama_cpp::llama_memory_clear(mem, false);
            run(n_prompt, n_gen.min(1))?;
            let mut samples = Vec::with_capacity(reps);
            for _ in 0..reps.max(1) {
                llama_cpp::llama_memory_clear(mem, false);
                let started = std::time::Instant::now();
                run(n_prompt, n_gen)?;
                samples.push(started.elapsed().as_nanos() as u64);
            }
            llama_cpp::llama_memory_clear(mem, true);
            Ok(samples)
        }
    }

    /// The slot with KV sequence id `seq` (an id below `n_slots`; checked when a request starts)
    pub fn slot(&self, seq: i32) -> &crate::native::slot::Slot {
        &self.slots[seq as usize]
    }

    pub fn slot_mut(&mut self, seq: i32) -> &mut crate::native::slot::Slot {
        &mut self.slots[seq as usize]
    }

    /// llama.cpp timing counters since the last `reset_timings`. llama.cpp counts every decode of more
    /// than one token as prompt processing (`llama-context.cpp`, `n_queued_tokens > 1`), so a check of
    /// MTP guesses would land in the prompt numbers; the stream measures generation itself then (the
    /// first slot's `mtp_timings`, the only slot MTP drafts in).
    pub fn timings(&self) -> GenerationTimings {
        if let Some(measured) = self.slot(crate::native::context::FIRST_SLOT).mtp_timings {
            return measured;
        }
        let d = unsafe { llama_cpp::llama_perf_context(self.ctx_ptr) };
        let per_second = |n: i32, ms: f64| if ms > 0.0 { n as f64 * 1000.0 / ms } else { 0.0 };
        GenerationTimings {
            prompt_n: d.n_p_eval,
            prompt_ms: d.t_p_eval_ms,
            prompt_per_second: per_second(d.n_p_eval, d.t_p_eval_ms),
            predicted_n: d.n_eval,
            predicted_ms: d.t_eval_ms,
            predicted_per_second: per_second(d.n_eval, d.t_eval_ms),
        }
    }
}



/// 🤫 Mute verbose native logs to prevent TUI visual noise.
#[allow(dead_code)]
extern "C" fn silent_llama_log(
    _level: i32,
    _text: *const c_char,
    _user_data: *mut std::ffi::c_void,
) {
}

/// llama.cpp lines that repeat once per tensor, metadata key, layer, graph node or token, so the
/// Engine log does not grow with the model size. The one-line summaries next to them stay (layers
/// offloaded, model / KV / compute buffer sizes, MoE cache size, load mode hints). Each entry is
/// the start of the line or a fixed phrase of one llama.cpp log call; a line that merely contains
/// a dot is kept.
const NOISE_PATTERNS: &[&str] = &[
    // one per tensor (llama-model-loader.cpp create_tensor and its buffer type overrides)
    "create_tensor:",
    "buffer type overridden to",
    // one per GGUF metadata key (llama-model-loader.cpp); Cluaiz reads the header itself (GgufProber)
    "llama_model_loader: - kv ",
    // one per layer (llama-model.cpp load_tensors, llama-kv-cache.cpp constructor)
    "assigned to device ",
    "llama_kv_cache: layer ",
    // one per mapped buffer (llama-model.cpp load_tensors); the GPU buffer line stays
    "CPU_Mapped model buffer size",
    // one per graph node at every graph reserve (llama-context.cpp llama_graph_n_input_tensors)
    "llama_graph_n_input_tensors:",
    // per token (ggml-cuda graph reuse)
    "CUDA Graph",
    "ggml_backend_cuda_graph_compute",
];

/// llama.cpp / ggml log lines go to the engine log (tracing), never straight to the terminal.
/// ggml_log_level: 4 = error, 3 = warn, everything else (info, debug, line continuation) = debug.
extern "C" fn llama_log_callback(
    level: std::ffi::c_int,
    text: *const std::ffi::c_char,
    _user_data: *mut std::ffi::c_void,
) {
    unsafe {
        if text.is_null() {
            return;
        }
        let c_str = std::ffi::CStr::from_ptr(text);
        let s = c_str.to_string_lossy();
        let trimmed = s.trim();
        // empty lines and the load progress dots (llama.cpp prints one "." per percent)
        let progress_dots = trimmed.bytes().all(|b| b == b'.');
        if progress_dots || NOISE_PATTERNS.iter().any(|&p| trimmed.contains(p)) {
            return;
        }
        match level {
            4 => {
                crate::native::load_steps::note_error(trimmed);
                tracing::error!("[llama.cpp] {}", trimmed)
            }
            3 => tracing::warn!("[llama.cpp] {}", trimmed),
            _ => tracing::debug!("[llama.cpp] {}", trimmed),
        }
    }
}

/// mtmd / CLIP (image and audio encoder) log lines go to the engine log like llama.cpp's. Its debug
/// lines that carry the prompt text (`add_text: ...`) are dropped: a chat never reaches a log.
extern "C" fn mtmd_log_callback(
    level: std::ffi::c_int,
    text: *const std::ffi::c_char,
    user_data: *mut std::ffi::c_void,
) {
    if text.is_null() {
        return;
    }
    // SAFETY: mtmd passes a NUL-terminated line valid for this call.
    let line = unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy();
    let trimmed = line.trim_start();
    if trimmed.starts_with("add_text") || trimmed.contains("callback returned text") {
        return;
    }
    llama_log_callback(level, text, user_data);
}

/// Sends llama.cpp / ggml and mtmd / CLIP logs to tracing, then loads the backends. Call before
/// `llama_backend_init` so backend start-up lines (e.g. `ggml_cuda_init`) do not go straight to the terminal.
pub fn route_llama_logs() {
    unsafe {
        llama_cpp::llama_log_set(Some(llama_log_callback), std::ptr::null_mut());
        crate::ffi::mtmd::mtmd_helper_log_set(Some(mtmd_log_callback), std::ptr::null_mut());
    }
    load_backends();
    static ABORT_REPORT: std::sync::Once = std::sync::Once::new();
    ABORT_REPORT.call_once(|| {
        crate::abort_report::install(&cluaiz_core::env::EnvironmentManager::current().global_dir)
    });
}

/// Loads the backend libraries beside the executable once: the CPU variant this processor supports
/// and any GPU pack. A GPU pack whose driver or device is missing is skipped by ggml, so models
/// then run on the CPU.
fn load_backends() {
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        let dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.to_string_lossy().into_owned()))
            .and_then(|dir| CString::new(dir).ok());
        // null: ggml's own search (the executable's folder, then the working folder)
        unsafe { llama_cpp::ggml_backend_load_all_from_path(dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr())) };
        let gpu = unsafe { llama_cpp::llama_supports_gpu_offload() };
        info!("🧩 [Llama-Engine] Backends loaded; GPU offload {}", if gpu { "available" } else { "not available, models run on the CPU" });
        cluaiz_hw::HardwareProber::set_backend_gpus(backend_gpus);
    });
}

/// The GPUs of the loaded backends with their memory now: dedicated GPUs, else integrated ones.
/// The hardware probe uses these when NVML finds no NVIDIA GPU (Metal on a Mac, Vulkan on AMD or
/// Intel); without them the planner saw no GPU there and placed every layer on the CPU.
fn backend_gpus() -> Vec<cluaiz_hw::GpuSubsystem> {
    let text = |ptr: *const c_char| {
        // SAFETY: ggml returns NUL-terminated names that live as long as the device
        (!ptr.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().into_owned())
    };
    for kind in [llama_cpp::GGML_BACKEND_DEVICE_TYPE_GPU, llama_cpp::GGML_BACKEND_DEVICE_TYPE_IGPU] {
        let mut gpus = Vec::new();
        for i in 0..unsafe { llama_cpp::ggml_backend_dev_count() } {
            let dev = unsafe { llama_cpp::ggml_backend_dev_get(i) };
            if dev.is_null() || unsafe { llama_cpp::ggml_backend_dev_type(dev) } != kind {
                continue;
            }
            let (mut free, mut total) = (0usize, 0usize);
            unsafe { llama_cpp::ggml_backend_dev_memory(dev, &mut free, &mut total) };
            let backend = text(unsafe { llama_cpp::ggml_backend_dev_name(dev) }).unwrap_or_default();
            let vendor = if backend.starts_with("CUDA") {
                "NVIDIA".to_string()
            } else if backend.starts_with("MTL") || backend.starts_with("Metal") {
                "Apple".to_string()
            } else {
                backend.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()
            };
            let (free, total) = (free as u64, total as u64);
            gpus.push(cluaiz_hw::GpuSubsystem {
                index: gpus.len() as u32,
                name: text(unsafe { llama_cpp::ggml_backend_dev_description(dev) }).unwrap_or(backend),
                vendor,
                vram_total_bytes: total,
                vram_free_bytes: free,
                vram_total_gb: cluaiz_core::bytes_to_gib(total),
                vram_available_gb: cluaiz_core::bytes_to_gib(free),
                integrated: kind == llama_cpp::GGML_BACKEND_DEVICE_TYPE_IGPU,
                ..Default::default()
            });
        }
        if !gpus.is_empty() {
            return gpus;
        }
    }
    Vec::new()
}

/// The GPU backends llama.cpp loaded, one entry per device, e.g. "CUDA0: NVIDIA GeForce RTX 3050".
/// Empty when no GPU pack loaded (none installed, or its driver is missing): models then run on the CPU.
pub fn loaded_gpu_backends() -> Vec<String> {
    route_llama_logs();
    let text = |ptr: *const c_char| {
        // SAFETY: ggml returns NUL-terminated names that live as long as the device
        (!ptr.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().into_owned())
    };
    let mut names = Vec::new();
    for i in 0..unsafe { llama_cpp::ggml_backend_dev_count() } {
        let dev = unsafe { llama_cpp::ggml_backend_dev_get(i) };
        if dev.is_null() {
            continue;
        }
        let kind = unsafe { llama_cpp::ggml_backend_dev_type(dev) };
        if kind != llama_cpp::GGML_BACKEND_DEVICE_TYPE_GPU && kind != llama_cpp::GGML_BACKEND_DEVICE_TYPE_IGPU {
            continue;
        }
        let name = text(unsafe { llama_cpp::ggml_backend_dev_name(dev) }).unwrap_or_default();
        let description = text(unsafe { llama_cpp::ggml_backend_dev_description(dev) }).unwrap_or_default();
        let integrated = if kind == llama_cpp::GGML_BACKEND_DEVICE_TYPE_IGPU { " (integrated)" } else { "" };
        names.push(format!("{name}: {description}{integrated}"));
    }
    names
}

/// True when a loaded backend can hold model layers. Without a GPU pack (or its driver) it is false
/// even on a machine with a GPU, and GGUF models are planned for the CPU.
pub fn gpu_offload_available() -> bool {
    // With the logs routed, so ggml's "load_backend: ..." lines go to the log, not the terminal
    route_llama_logs();
    unsafe { llama_cpp::llama_supports_gpu_offload() }
}

/// `GGML_TYPE_COUNT` of the bundled ggml (`ggml/include/ggml.h`): tensor types are numbered below it
const GGML_TYPE_COUNT: i32 = 44;

/// The tensor types this build of llama.cpp can read (lower case: `q4_k`, `tq1_0`, `mxfp4`, …),
/// from ggml's own table. A GGUF with a type not in it cannot be loaded.
pub fn tensor_type_names() -> Vec<String> {
    (0..GGML_TYPE_COUNT)
        .filter_map(|kind| {
            // SAFETY: every number below GGML_TYPE_COUNT has an entry; a null name is skipped
            let name = unsafe { llama_cpp::ggml_type_name(kind) };
            (!name.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().to_lowercase())
        })
        .filter(|name| !name.is_empty() && !name.contains("removed"))
        .collect()
}

pub fn print_memory_trace(step: &str) {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let free_ram_gb = sys.available_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let total_ram_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);

    tracing::debug!(
        "🆘 [MEMORY TRACE: {}] Free RAM: {:.2} GB / {:.2} GB",
        step, free_ram_gb, total_ram_gb
    );
}

impl NativeLlama {
    /// 🧬 Load a model and initialize context with industrial booster params.
    pub fn load(
        model_path: &str,
        model_params: LlamaModelParams,
        mut ctx_params: LlamaContextParams,
        dna: &mut StructuralDNA,
        kv_cache_quantization_mode: u8,
        context_shifting_mode: u8,
        speculative_decoding_mode: u8,
        moe_controller: Option<Arc<std::sync::Mutex<()>>>,
    ) -> anyhow::Result<Self> {
        route_llama_logs();

        // ══ HARDWARE OPTIMIZATION (Hardware Overrides) ══
        // We now use llama_log_callback to pipe all logs instead of swallowing them.

        // 🚀 Backend Init: Already handled globally by cluaiz_kernel_init() in ffi_exports.rs.
        // DO NOT call llama_backend_init() here — it WIPES existing CUDA registration.
        // DO NOT register CUDA here — it causes VRAM allocation even in CPU mode (n_gpu_layers=0)
        // because #[cfg(feature = "cuda")] is compile-time, not runtime.

        let c_path = CString::new(model_path)?;

        let model_size_bytes = std::fs::metadata(model_path).map(|m| m.len()).unwrap_or(0);
        let model_size_gb = model_size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);

        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        let available_ram_gb = sys.available_memory() as f64 / (1024.0 * 1024.0 * 1024.0);

        // 🛡️ Fail-Fast Pre-Allocation Gate:
        // If model is targeting CPU (n_gpu_layers == 0) and exceeds physical available RAM,
        // abort immediately. Calling llama.cpp will attempt to allocate a CPU_REPACK buffer
        // triggering Windows pagefile thrashing and 100% SSD lockup.
        // An mmap load without repack copies nothing into RAM (the planner's disk-read mode), so it passes.
        let reads_from_disk = model_params.is_mmap() && !model_params.use_extra_bufts;
        if model_params.n_gpu_layers == 0 && model_size_gb > available_ram_gb && !reads_from_disk {
            tracing::error!(
                "❌ [Native-Llama] Model size ({:.2} GB) exceeds available system RAM ({:.2} GB). \
                 Refusing CPU load to prevent SSD pagefile thrashing and lockup.",
                model_size_gb, available_ram_gb
            );
            return Err(anyhow::anyhow!(
                "Insufficient RAM to load model on CPU. Model: {:.2} GB, Available RAM: {:.2} GB. SSD thrashing prevented.",
                model_size_gb, available_ram_gb
            ));
        }

        print_memory_trace("1. BEFORE MODEL LOAD");
        tracing::info!("📊 [Native-Llama] FFI Parameters: n_gpu_layers = {}, load_mode = {}, n_threads = {}, n_threads_batch = {}", model_params.n_gpu_layers, model_params.load_mode, ctx_params.n_threads, ctx_params.n_threads_batch);
        info!(
            "🧬 [Native-Llama] Loading model: {} | ctx: {} tokens",
            model_path, ctx_params.n_ctx
        );
        crate::native::load_steps::clear_error();
        let mut model_params = model_params;
        // MTP asked for: speculative_decoding_mode 1 = on (settings `optimization.mtp = on`), 2 = on with
        // the per-answer guard (Auto, see `stream/mtp_guard.rs`). The CLUAIZ_MTP test override wins
        // both ways (on without the guard, or off). The NextN layers are left out of a load unless
        // asked for (llama.cpp `load_mtp`)
        let mtp_override = crate::native::speculative::env_override();
        let mtp_requested = mtp_override.unwrap_or(matches!(speculative_decoding_mode, 1 | 2));
        let mtp_guard = speculative_decoding_mode == 2 && mtp_override.is_none();
        if mtp_requested {
            model_params.load_mtp = true;
        }
        if crate::native::load_steps::observed() && model_params.progress_callback.is_none() {
            model_params.progress_callback = Some(crate::native::load_steps::weights_progress);
        }
        let mut n_gpu_layers_loaded = model_params.n_gpu_layers;
        let mut model_ptr =
            unsafe { llama_cpp::llama_model_load_from_file(c_path.as_ptr(), model_params) };

        print_memory_trace("2. AFTER MODEL LOAD");

        // 🔒 Mlock Graceful Fallback
        if model_ptr.is_null() && model_params.is_mlock() {
            warn!("🔒 [Arbiter] mlock failed. Falling back to high-speed mmap...");
            crate::native::load_steps::emit(crate::native::load_steps::LoadStep::Fallback("without mlock"));
            let mut fallback_params = model_params;
            fallback_params.set_mlock(false);
            model_ptr =
                unsafe { llama_cpp::llama_model_load_from_file(c_path.as_ptr(), fallback_params) };
        }

        // 🛡️ CERD DOCTRINE GPU-FALLBACK (No Hardcoded Strings)
        // If Model Load fails with n_gpu_layers != 0 (e.g. -1 for all layers, or >0), the CUDA backend
        // likely doesn't support the tensor format (e.g., TQ1_0 or TQ2_0 BitNet models).
        // We must gracefully fallback to CPU-only.
        if model_ptr.is_null() && model_params.n_gpu_layers > 1 {
            tracing::info!("⚠️ [Native-Llama] VRAM allocation pressure during model load. Clamping n_gpu_layers to {} and retrying...", model_params.n_gpu_layers / 2);
            crate::native::load_steps::emit(crate::native::load_steps::LoadStep::Fallback("half the GPU layers"));
            let mut half_params = model_params;
            half_params.n_gpu_layers /= 2;
            n_gpu_layers_loaded = half_params.n_gpu_layers;
            model_ptr =
                unsafe { llama_cpp::llama_model_load_from_file(c_path.as_ptr(), half_params) };
        }

        // 🛡️ CERD DOCTRINE GPU-FALLBACK (No Hardcoded Strings)
        // If Model Load fails with n_gpu_layers != 0 (e.g. -1 for all layers, or >0), the CUDA backend
        // likely doesn't support the tensor format (e.g., TQ1_0 or TQ2_0 BitNet models).
        // We must gracefully fallback to CPU-only if RAM allows.
        if model_ptr.is_null() && model_params.n_gpu_layers != 0 {
            if model_size_gb > available_ram_gb {
                tracing::error!(
                    "❌ [Native-Llama] Model load failed on GPU and model size ({:.2} GB) exceeds available RAM ({:.2} GB). Refusing CPU fallback to prevent SSD thrashing.",
                    model_size_gb, available_ram_gb
                );
                return Err(anyhow::anyhow!(
                    "Model failed on GPU and exceeds available RAM ({:.2} GB > {:.2} GB). CPU fallback aborted to prevent SSD thrashing.",
                    model_size_gb, available_ram_gb
                ));
            }
            tracing::warn!("⚠️ [Native-Llama] Model Load Failed on GPU. Falling back to CPU-only...");
            crate::native::load_steps::emit(crate::native::load_steps::LoadStep::Fallback("CPU only"));
            let mut cpu_params = model_params;
            cpu_params.n_gpu_layers = 0; // Force CPU
            n_gpu_layers_loaded = 0;
            cpu_params.no_host = false; // CRITICAL: Must allow host memory allocation for CPU inference!
            model_ptr =
                unsafe { llama_cpp::llama_model_load_from_file(c_path.as_ptr(), cpu_params) };
        }

        // 🚨 Ultimate Mmap Fallback
        // If it STILL fails on CPU, it might be an mmap mapping limitation (e.g. Windows file locking or unsupported tensor alignment).
        if model_ptr.is_null() && model_params.is_mmap() {
            // Check available system RAM first to prevent disk thrashing OOM
            let model_size_bytes = std::fs::metadata(model_path).map(|m| m.len()).unwrap_or(0);
            let model_size_gb = model_size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);

            let mut sys = sysinfo::System::new();
            sys.refresh_memory();
            let available_ram_gb = sys.available_memory() as f64 / (1024.0 * 1024.0 * 1024.0);

            if model_size_gb > available_ram_gb {
                tracing::error!(
                    "❌ [Native-Llama] Model size ({:.2} GB) exceeds available system RAM ({:.2} GB). \
                     Refusing to fall back to use_mmap = false to prevent SSD pagefile thrashing and lockup.",
                    model_size_gb,
                    available_ram_gb
                );
                return Err(anyhow::anyhow!(
                    "Insufficient RAM to load model. Model: {:.2} GB, Available RAM: {:.2} GB. SSD thrashing prevented.",
                    model_size_gb,
                    available_ram_gb
                ));
            }

            tracing::warn!("⚠️ [Native-Llama] Model Load Failed with mmap. Falling back to RAM allocation (use_mmap = false)...");
            crate::native::load_steps::emit(crate::native::load_steps::LoadStep::Fallback("CPU only, without mmap"));
            let mut ram_params = model_params;
            ram_params.n_gpu_layers = 0;
            n_gpu_layers_loaded = 0;
            ram_params.no_host = false;
            ram_params.set_mmap(false);
            model_ptr =
                unsafe { llama_cpp::llama_model_load_from_file(c_path.as_ptr(), ram_params) };
        }

        if model_ptr.is_null() {
            return Err(crate::native::load_steps::LoadFailure::now("model").into());
        }

        let model_dir = std::path::Path::new(model_path)
            .parent()
            .unwrap_or(std::path::Path::new("."));
        tracing::info!(
            "🧬 [Native-Llama] Starting DNA Discovery for: {:?}",
            model_dir
        );

        dna.weights_already_loaded = true;

        // Save the requested context size to prevent it from being overwritten by the global GPU VRAM arbiter in CPU-only mode
        let requested_n_ctx = ctx_params.n_ctx;

        if let Err(e) = dna.discover_from_path(model_dir) {
            tracing::info!("⚠️ [Native-Llama] DNA Discovery Failed: {}", e);
        }

        let (native_start, native_end) = crate::native::templater::extract_thinking_tags_native(
            model_ptr,
            dna.chat_template.as_deref(),
        );
        dna.think_tag_schema = native_start.clone().unwrap_or_default();
        dna.think_end_schema = native_end.clone().unwrap_or_default();
        if let Some(st) = native_start {
            info!(
                "🧠 [Native-Llama] llama.cpp detected native thinking start tag: {:?}",
                st
            );
        }
        if let Some(et) = native_end {
            info!(
                "🧠 [Native-Llama] llama.cpp detected native thinking end tag: {:?}",
                et
            );
        }

        // Ensure n_ctx is strictly bound by Negotiator's requested limit, preventing 256k token (14.4 GB) KV Cache allocations
        ctx_params.n_ctx = requested_n_ctx;
        info!(
            "🎯 [Native-Llama] Hardware Handshake: Context Window strictly locked to: {} tokens",
            ctx_params.n_ctx
        );

        let mut speculative_decoding_mode = speculative_decoding_mode;
        if dna.requires_fp16_kv() || !dna.supports_flash_attention() {
            info!("🛡️ [Native-Llama] Non-standard attention / recurrent architecture: Disabling speculative decoding.");
            speculative_decoding_mode = 0;
        }

        unsafe {
            // Ensure CUDA graphs remain enabled for maximum GPU inference throughput.
            std::env::remove_var("GGML_CUDA_DISABLE_GRAPHS");
        }

        // KV placement and op offload come from the plan (caller's params); only logged here
        if model_params.n_gpu_layers != 0 {
            info!("🧠 [Native-Llama] op_offload = {}", ctx_params.op_offload);
            if ctx_params.offload_kqv == 1 {
                info!("🧠 [Native-Llama] KV Cache offloaded to dedicated GPU VRAM (Single Source of Truth).");
            } else {
                info!("🧠 [Native-Llama] KV Cache placed in System Host RAM (Single Source of Truth).");
            }
        }

        // 🛡️ Disable C-FFI per-tensor eval callback to eliminate CUDA Pointer Desynchronization
        // and OS interrupt thrashing. Model stays fully resident in statically assigned VRAM/RAM.
        ctx_params.cb_eval = std::ptr::null_mut();
        ctx_params.cb_eval_user_data = std::ptr::null_mut();

        // 🛡️ Dynamic Model Header Truth (Native C++ Engine & Tensor Geometry)
        let is_pure_recurrent = unsafe { llama_cpp::llama_model_is_recurrent(model_ptr) };

        info!("🔍 [Native-Llama] Model Header Truth: is_pure_recurrent={}", is_pure_recurrent);

        // Flash attention comes from the caller's params (user setting / request); only recurrent models force it off
        if is_pure_recurrent {
            info!("🛡️ [Native-Llama] Pure recurrent architecture (SSM/Mamba/RWKV): Disabling Flash Attention.");
            ctx_params.flash_attn_type = 0;
            speculative_decoding_mode = 0;
            ctx_params.type_k = 1; // GGML_TYPE_F16
            ctx_params.type_v = 1; // GGML_TYPE_F16
        }
        info!(
            "⚡ [Native-Llama] flash_attn_type={} (-1 auto, 0 off, 1 on), threads {}/{}",
            ctx_params.flash_attn_type, ctx_params.n_threads, ctx_params.n_threads_batch
        );

        // MTP: a recurrent or hybrid model keeps a few recurrent-state snapshots so a refused guess
        // can be rolled back (llama.cpp `need_n_rs_seq`: the draft size)
        let n_layer_nextn = unsafe { llama_cpp::llama_model_n_layer_nextn(model_ptr) };
        let mtp_draft_max = crate::native::speculative::draft_max();
        let mtp_wanted = mtp_requested && n_layer_nextn > 0;
        if mtp_requested && n_layer_nextn <= 0 {
            info!("🔮 [MTP] MTP asked for, but this model has no multi-token-prediction layers: decoding without it");
        }
        if mtp_wanted {
            ctx_params.n_rs_seq = ctx_params.n_rs_seq.max(mtp_draft_max as u32);
        }

        print_memory_trace("4. BEFORE CONTEXT CREATION");
        crate::native::load_steps::emit(crate::native::load_steps::LoadStep::Context);
        let mut ctx_ptr = unsafe { llama_cpp::llama_init_from_model(model_ptr, ctx_params) };
        print_memory_trace("5. AFTER CONTEXT CREATION");

        // 🛡️ CERD DOCTRINE FA-FALLBACK
        // If Context Init fails with Flash Attention, fallback without Flash Attention (enforcing F16 V-cache as required by llama.cpp)
        if ctx_ptr.is_null() && ctx_params.flash_attn_type > 0 {
            tracing::info!("⚠️ [Native-Llama] Context Init Failed with Flash Attention ON. Retrying with fallback...");
            crate::native::load_steps::emit(crate::native::load_steps::LoadStep::Fallback("without flash attention"));
            let mut fallback_ctx_params = ctx_params;
            fallback_ctx_params.flash_attn_type = 0;
            fallback_ctx_params.type_v = 1; // Upstream llama.cpp requires F16 V-cache when FA is disabled
            ctx_ptr = unsafe { llama_cpp::llama_init_from_model(model_ptr, fallback_ctx_params) };
        }

        if ctx_ptr.is_null() {
            unsafe { llama_cpp::llama_model_free(model_ptr) };
            return Err(crate::native::load_steps::LoadFailure::now("context").into());
        }

        // All repeating layers on the GPU (the output head works on one token per prompt) and no tensor
        // sent to the CPU by an override (MoE experts) = nothing of the prompt is computed in RAM
        let n_layer = unsafe { llama_cpp::llama_model_n_layer(model_ptr) };
        let weights_in_ram = !model_params.tensor_buft_overrides.is_null()
            || (n_gpu_layers_loaded >= 0 && n_gpu_layers_loaded < n_layer);
        let weights_in_ram_with_gpu = weights_in_ram
            && !model_params.is_cpu_only()
            && ctx_params.op_offload != 0
            && unsafe { llama_cpp::llama_supports_gpu_offload() };

        let mut llama = Self {
            model_ptr,
            ctx_ptr,
            interrupt_signal: Arc::new(AtomicBool::new(false)),
            n_ctx: unsafe { slot_context(ctx_ptr, ctx_params.n_ctx, ctx_params.n_seq_max) },
            n_slots: ctx_params.n_seq_max.max(1),
            n_batch: if ctx_params.n_ctx == 0 {
                ctx_params.n_batch
            } else {
                std::cmp::min(ctx_params.n_ctx, ctx_params.n_batch)
            },
            kv_cache_quantization_mode,
            context_shifting_mode,
            speculative_decoding_mode,
            moe_controller,
            n_gpu_layers_loaded,
            weights_in_ram_with_gpu,
            chat_templates: crate::native::templater::parse_templates(model_ptr, dna.chat_template.as_deref()),
            chat_templates_src: dna.chat_template.clone(),
            chat_tools: None,
            slots: crate::native::slot::Slot::all(ctx_params.n_seq_max),
            prompt_cache: crate::native::prompt_cache::PromptCache::from_env(),
            keys_can_shift: cluaiz_core::KvCacheQuantization::keys_can_shift(ctx_params.type_k),
            mtp: None,
            mtp_guard,
            decode_per_second: None,
            moe_prefetch_bytes: 0,
        };
        if mtp_wanted {
            match crate::native::speculative::MtpDrafter::new(model_ptr, ctx_ptr, mtp_draft_max) {
                Ok(drafter) => {
                    info!("🔮 [MTP] Drafting up to {} tokens per step with the model's {} NextN layer(s)", drafter.n_max(), n_layer_nextn);
                    llama.mtp = Some(drafter);
                }
                Err(reason) => warn!("🔮 [MTP] Not used: {reason}"),
            }
        }
        crate::native::load_steps::emit(crate::native::load_steps::LoadStep::Warmup);
        llama.warmup();
        Ok(llama)
    }

    /// llama.cpp's own load-time warmup (`common_init_from_params`): one decode of BOS + EOS, then the
    /// memory is cleared. Weights get paged in and GPU kernels initialised during load instead of on
    /// the user's first message. With layers on the GPU the decode is one full batch instead, so the
    /// GPU's memory pool grows to its peak now (about 0.6 GB for Qwen3-4B at batch 512): the memory
    /// measured after load is then what the model really takes, and the planner learns it
    /// (`cluaiz_plan::margin`). A failure only logs: the model itself is loaded and usable.
    fn warmup(&mut self) {
        unsafe {
            // Encoder-decoder models need an encode pass first (llama.cpp does that); not used for chat here
            if llama_cpp::llama_model_has_encoder(self.model_ptr) {
                return;
            }
            let vocab = llama_cpp::llama_model_get_vocab(self.model_ptr);
            // LLAMA_TOKEN_NULL (-1) = the model has no such token
            let mut tokens: Vec<i32> = [llama_cpp::llama_vocab_bos(vocab), llama_cpp::llama_vocab_eos(vocab)]
                .into_iter()
                .filter(|t| *t >= 0)
                .collect();
            if tokens.is_empty() {
                tokens.push(0);
            }
            if self.n_gpu_layers_loaded != 0 {
                let full = self.n_batch.min(self.n_ctx).max(1) as usize;
                let fill = tokens[0];
                tokens.resize(full, fill);
            }
            tokens.truncate(self.n_batch.max(1) as usize);
            let batch = llama_cpp::llama_batch_get_one(tokens.as_mut_ptr(), tokens.len() as i32);
            if llama_cpp::llama_decode(self.ctx_ptr, batch) != 0 {
                warn!("⚠️ [Native-Llama] Warmup decode failed; the first message will pay the warmup cost");
            }
            llama_cpp::llama_memory_clear(llama_cpp::llama_get_memory(self.ctx_ptr), true);
            llama_cpp::llama_synchronize(self.ctx_ptr);
            llama_cpp::llama_perf_context_reset(self.ctx_ptr);
        }
    }

    /// The fork's MoE expert prefetch for this context: before each MoE cache upload, the OS is asked to
    /// read the selected host experts (at most `max_bytes` per upload); 0 = off. Advisory: a failed
    /// prefetch only logs a warning and the upload reads the pages as before. The planner decides the
    /// value (`cluaiz_plan::expert_prefetch`); the context keeps it until it is freed.
    pub fn set_moe_prefetch(&mut self, max_bytes: usize) {
        if self.ctx_ptr.is_null() || (max_bytes == 0 && self.moe_prefetch_bytes == 0) {
            return;
        }
        // SAFETY: ctx_ptr is this llama's live context; the call only updates the fork's table keyed by its backends
        unsafe { llama_cpp::llama_cluaiz_set_moe_prefetch(self.ctx_ptr, max_bytes) };
        self.moe_prefetch_bytes = max_bytes;
    }

    /// Drops this context's prefetch entry before the context is freed (the entry is keyed by its backends)
    fn clear_moe_prefetch(&mut self) {
        if self.moe_prefetch_bytes > 0 && !self.ctx_ptr.is_null() {
            // SAFETY: called while ctx_ptr is still live, right before llama_free
            unsafe { llama_cpp::llama_cluaiz_set_moe_prefetch(self.ctx_ptr, 0) };
        }
    }

    pub fn resize_context(&mut self, mut ctx_params: LlamaContextParams) -> anyhow::Result<()> {
        if self.model_ptr.is_null() {
            return Err(anyhow::anyhow!("Cannot resize context: Model not loaded"));
        }
        // The slots stay as loaded
        ctx_params.n_seq_max = self.n_slots;
        // 🛡️ Skip redundant context re-allocations if parameters are unchanged
        if self.n_ctx * self.n_slots == ctx_params.n_ctx
            && self.n_batch == ctx_params.n_batch
            && !self.ctx_ptr.is_null()
        {
            return Ok(());
        }

        let is_pure_recurrent = unsafe { llama_cpp::llama_model_is_recurrent(self.model_ptr) };

        if is_pure_recurrent {
            ctx_params.flash_attn_type = 0;
            ctx_params.type_k = 1;
            ctx_params.type_v = 1;
        } else {
            ctx_params.flash_attn_type = -1; // Auto (probed per layer by llama.cpp)
        }

        unsafe {
            if !self.ctx_ptr.is_null() {
                self.clear_moe_prefetch();
                llama_cpp::llama_free(self.ctx_ptr);
            }
            self.ctx_ptr = llama_cpp::llama_init_from_model(self.model_ptr, ctx_params);
            if self.ctx_ptr.is_null() {
                return Err(anyhow::anyhow!("Context Resize Failure"));
            }
            if self.moe_prefetch_bytes > 0 {
                llama_cpp::llama_cluaiz_set_moe_prefetch(self.ctx_ptr, self.moe_prefetch_bytes);
            }
            self.n_ctx = slot_context(self.ctx_ptr, ctx_params.n_ctx, self.n_slots);
            self.keys_can_shift = cluaiz_core::KvCacheQuantization::keys_can_shift(ctx_params.type_k);
            self.n_batch = if ctx_params.n_ctx == 0 {
                ctx_params.n_batch
            } else {
                std::cmp::min(ctx_params.n_ctx, ctx_params.n_batch)
            };
        }
        Ok(())
    }

    pub fn stitch_signal(
        &mut self,
        signal_id: i32,
        _offset: i32,
        length: i32,
    ) -> anyhow::Result<()> {
        unsafe {
            let memory = llama_cpp::llama_get_memory(self.ctx_ptr);
            llama_cpp::llama_memory_seq_cp(memory, signal_id, 0, 0, length);
        }
        Ok(())
    }

    /// 💾 Save Prompt Cache to disk
    pub fn save_prompt_cache(&self, path: &str, tokens: &[i32]) -> anyhow::Result<()> {
        info!("💾 [Native-Llama] Saving prompt cache to: {}", path);
        let c_path = std::ffi::CString::new(path)?;
        unsafe {
            let success = llama_cpp::llama_state_save_file(
                self.ctx_ptr,
                c_path.as_ptr(),
                tokens.as_ptr(),
                tokens.len(),
            );
            if !success {
                return Err(anyhow::anyhow!("Failed to save prompt cache to {}", path));
            }
        }
        Ok(())
    }

    /// 💾 Load Prompt Cache from disk
    pub fn load_prompt_cache(&mut self, path: &str) -> anyhow::Result<Vec<i32>> {
        info!("💾 [Native-Llama] Loading prompt cache from: {}", path);
        let c_path = std::ffi::CString::new(path)?;
        let mut tokens = vec![0i32; self.n_ctx as usize];
        let mut n_tokens_out: usize = 0;

        unsafe {
            let success = llama_cpp::llama_state_load_file(
                self.ctx_ptr,
                c_path.as_ptr(),
                tokens.as_mut_ptr(),
                tokens.len(),
                &mut n_tokens_out as *mut usize,
            );
            if !success {
                return Err(anyhow::anyhow!("Failed to load prompt cache from {}", path));
            }
        }
        tokens.truncate(n_tokens_out);
        Ok(tokens)
    }

    /// 🧠 Prefill a prompt into the KV cache (Context State) without generating tokens.
    pub fn prefill_prompt(&mut self, prompt: &str) -> anyhow::Result<Vec<i32>> {
        unsafe {
            // 🧹 KV Cache Flush: Ensure KV cache is clear before starting new prefill
            let mem = llama_cpp::llama_get_memory(self.ctx_ptr);
            llama_cpp::llama_memory_seq_rm(mem, 0, -1, -1);

            let vocab = llama_cpp::llama_model_get_vocab(self.model_ptr);
            let n_vocab = llama_cpp::llama_vocab_n_tokens(vocab);

            if n_vocab <= 0 {
                return Err(anyhow::anyhow!("💀 Invalid model vocabulary"));
            }

            let c_prompt = std::ffi::CString::new(prompt.to_string())?;

            // 1. Tokenize
            tracing::info!(
                "🧠 [Native-Llama] Starting tokenization of prompt (len: {})...",
                prompt.len()
            );
            let mut tokens = vec![0i32; prompt.len() + 8];
            let n_tokens = llama_cpp::llama_tokenize(
                vocab,
                c_prompt.as_ptr(),
                prompt.len() as i32,
                tokens.as_mut_ptr(),
                tokens.len() as i32,
                true,
                true,
            );

            if n_tokens < 0 {
                tracing::error!("❌ [Native-Llama] Tokenization failed!");
                return Err(anyhow::anyhow!("Tokenization failed"));
            }
            tokens.truncate(n_tokens as usize);
            tracing::debug!(
                "🧠 [Native-Llama] Tokenization successful: {} tokens",
                tokens.len()
            );

            // 2. Initial Batch Decode (Prefill) with Chunking
            let chunk_size = self.n_batch as i32;
            tracing::debug!(
                "🧠 [Native-Llama] Initializing llama batch of size {}...",
                chunk_size
            );
            let mut batch = llama_cpp::llama_batch_init(chunk_size, 0, 1);

            let mut tokens_processed = 0;

            for current_chunk in self.prompt_chunk_lens(tokens.len(), usize::MAX) {
                let current_chunk = current_chunk.min(tokens.len() - tokens_processed);
                if current_chunk == 0 {
                    break;
                }

                for i in 0..current_chunk {
                    let global_i = tokens_processed + i;
                    *batch.token.add(i) = tokens[global_i];
                    *batch.pos.add(i) = global_i as i32;
                    *batch.n_seq_id.add(i) = 1;
                    *(*batch.seq_id.add(i)).add(0) = 0;
                    *batch.logits.add(i) = if global_i == tokens.len() - 1 { 1 } else { 0 };
                }
                batch.n_tokens = current_chunk as i32;

                tracing::debug!(
                    "🧠 [Native-Llama] Prefilling chunk of {} tokens ({} / {})...",
                    current_chunk,
                    tokens_processed + current_chunk,
                    tokens.len()
                );
                if llama_cpp::llama_decode(self.ctx_ptr, batch) != 0 {
                    tracing::error!("❌ [Native-Llama] llama_decode failed!");
                    llama_cpp::llama_batch_free(batch);
                    return Err(anyhow::anyhow!(
                        "Prefill decode failed at chunk starting at {}",
                        tokens_processed
                    ));
                }
                tracing::debug!("🧠 [Native-Llama] Decoded chunk successfully");

                tokens_processed += current_chunk;
            }

            tracing::debug!("🧠 [Native-Llama] Prefill complete, freeing batch...");
            llama_cpp::llama_batch_free(batch);

            Ok(tokens)
        }
    }

    pub fn stream_tokens(
        &mut self,
        prompt: &str,
        max_tokens: usize,
        dna: &StructuralDNA,
        last_prefilled_tokens: &[i32],
        callback: Box<dyn FnMut(String) -> bool + Send + 'static>,
    ) -> anyhow::Result<Vec<i32>> {
        crate::native::stream::stream_tokens(
            self,
            prompt,
            max_tokens,
            dna,
            last_prefilled_tokens,
            callback,
        )
    }
}

impl Drop for NativeLlama {
    fn drop(&mut self) {
        unsafe {
            // Parsed templates reference the model's vocab: free them first
            if !self.chat_templates.is_null() {
                llama_cpp::llama_chat_templates_handle_free(self.chat_templates);
            }
            self.chat_tools = None;
            // The draft context reads the target context: freed first
            self.mtp = None;
            if !self.ctx_ptr.is_null() {
                self.clear_moe_prefetch();
                llama_cpp::llama_free(self.ctx_ptr);
            }
            if !self.model_ptr.is_null() {
                llama_cpp::llama_model_free(self.model_ptr);
            }
        }
    }
}

// SAFETY: NativeLlama encapsulates raw FFI pointers (*mut c_void) to llama.cpp model and context.
// 1. Send: Ownership can be transferred safely across threads because the underlying C pointers
//    are not tied to thread-local storage and remain valid until NativeLlama is dropped.
// 2. Sync: Implementing Sync is sound because all inference, decoding, sampling, and mutation
//    methods (stream_tokens, prefill, stitch_signal, load_prompt_cache) strictly require
//    exclusive mutable references (&mut self). Rust's static borrow checker guarantees that
//    concurrent threads cannot invoke mutating FFI calls on the underlying llama_context simultaneously.
unsafe impl Send for NativeLlama {}
unsafe impl Sync for NativeLlama {}

#[cfg(test)]
mod tests {
    use super::prompt_chunk_lens;

    #[test]
    fn prompt_chunks_are_full_with_no_small_tail() {
        // a tail below 32 is evened out with the chunk before it (the laptop benchmark: 522 -> 261 + 261)
        assert_eq!(prompt_chunk_lens(522, 512, 32), vec![261, 261]);
        assert_eq!(prompt_chunk_lens(535, 512, 32), vec![268, 267]);
        assert_eq!(prompt_chunk_lens(1040, 512, 32), vec![512, 264, 264]);
        // a tail of 32 or more stays, like llama.cpp (the T4 benchmark: 544, 1085)
        assert_eq!(prompt_chunk_lens(544, 512, 32), vec![512, 32]);
        assert_eq!(prompt_chunk_lens(1085, 512, 32), vec![512, 512, 61]);
        // one chunk, exact multiples, a small cap (background prompts: 64)
        assert_eq!(prompt_chunk_lens(300, 512, 32), vec![300]);
        assert_eq!(prompt_chunk_lens(1024, 512, 32), vec![512, 512]);
        assert_eq!(prompt_chunk_lens(74, 64, 32), vec![37, 37]);
        // min_batch 0 (model fully on the GPU, or no GPU): always llama.cpp's cut
        assert_eq!(prompt_chunk_lens(535, 512, 0), vec![512, 23]);
        // evening out would still leave chunks below 32: kept as llama.cpp cuts it
        assert_eq!(prompt_chunk_lens(50, 40, 32), vec![40, 10]);
        // never empty or 0, even for empty input or a broken max
        assert_eq!(prompt_chunk_lens(0, 512, 32), vec![1]);
        assert_eq!(prompt_chunk_lens(10, 0, 32), vec![1; 10]);
        for n in 1..3000usize {
            for max in [1usize, 7, 32, 64, 256, 512, 2048] {
                let lens = prompt_chunk_lens(n, max, 32);
                assert_eq!(lens.iter().sum::<usize>(), n, "n {} max {}: covers the prompt", n, max);
                assert!(lens.iter().all(|&l| l >= 1 && l <= max), "n {} max {} -> {:?}", n, max, lens);
                assert_eq!(lens.len(), n.div_ceil(max), "n {} max {}: chunk count must not grow", n, max);
            }
        }
    }
}
