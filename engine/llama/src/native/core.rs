use crate::ffi::llama_cpp::{self, LlamaContextParams, LlamaModelParams};
use cluaiz_models::types::StructuralDNA;
use std::ffi::CString;
use std::os::raw::c_char;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tracing::{info, warn};

#[path = "core_load.rs"]
mod core_load;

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
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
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
    #[serde(deserialize_with = "cluaiz_core::wire::word")]
    pub stop: cluaiz_core::wire::Word,
    /// How the KV cache was matched: "prefix" (only the common prefix is kept) or "chunk"
    /// (llama-server `--cache-reuse`: shared chunks after it are moved too)
    #[serde(deserialize_with = "cluaiz_core::wire::word")]
    pub kv_reuse: cluaiz_core::wire::Word,
    /// Prompt tokens kept by moving shared chunks (part of `cache_n`)
    pub reused_chunk_tokens: usize,
    /// Prompt tokens processed for this request (`prompt_tokens - cache_n`)
    pub processed_tokens: usize,
    /// Why they were processed: "cold" (nothing cached), "append" (the prompt continues the
    /// cache), "edit" (the prompt differs inside the cache from `edit_at`), "history_drop" (old
    /// turns dropped to fit), "shift" (a continuation shifted the context), "restart" (the cache
    /// could not be cut at the change: sliding-window or recurrent memory), "media"
    #[serde(deserialize_with = "cluaiz_core::wire::word")]
    pub cause: cluaiz_core::wire::Word,
    /// First prompt position that differs from the cache (causes "edit" and "restart")
    pub edit_at: Option<usize>,
    /// Messages the chat template did not show (indexes; see `missing_messages`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub template_dropped: Vec<usize>,
    /// The rendered prompt, when the request asked for it (`return_prompt`, for template tests)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// MTP guesses in this answer, when MTP drafted (none = MTP not used)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtp: Option<MtpReport>,
    /// Timings and thinking of the same generation: the host's `last_*` may be of a request that ended since.
    /// The engine report shows them beside the context, not in it
    #[serde(skip)]
    pub timings: Option<GenerationTimings>,
    #[serde(skip)]
    pub thinking: Option<ThinkingReport>,
}

/// MTP speculative decoding in one answer: tokens the drafter guessed and the target kept
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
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
    #[serde(deserialize_with = "cluaiz_core::wire::word")]
    pub ended_by: cluaiz_core::wire::Word,
}

/// Timings of the last generation, measured by llama.cpp itself (the numbers llama-cli and
/// llama-server print). Field names match llama-server's `timings` object.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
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
            let wait = || if llama_cpp::llama_synchronize(ctx) { Ok(()) } else { Err(anyhow::anyhow!("The device failed during the benchmark")) };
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
                    wait()?;
                }
                // a prompt-only run draws no generation token (llama-bench runs no generation there)
                if n_gen == 0 {
                    return Ok(());
                }
                let mut token = bos.unwrap_or_else(|| random_token());
                for _ in 0..n_gen {
                    decode(std::slice::from_mut(&mut token))?;
                    wait()?;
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

impl Drop for NativeLlama {
    fn drop(&mut self) {
        unsafe {
            // Parsed templates reference the model's vocab: free them first
            if !self.chat_templates.is_null() {
                llama_cpp::llama_chat_templates_handle_free(self.chat_templates);
            }
            self.chat_tools = None;
            // The draft context reads the target context: freed first
            let mut freed = self.mtp.take().is_none_or(crate::native::speculative::MtpDrafter::free);
            if !self.ctx_ptr.is_null() {
                self.clear_moe_prefetch();
                freed &= llama_cpp::llama_free(self.ctx_ptr);
            }
            // A context that could not be freed may still have work that reads the weights
            if !freed {
                tracing::error!("❌ [Native-Llama] The device failed while the model was unloaded; its memory is free again when the program ends");
            } else if !self.model_ptr.is_null() {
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
