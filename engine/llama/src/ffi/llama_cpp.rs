//! 🏛️ Sovereign FFI: Industrial Llama.cpp Bindings
//! This module provides direct access to the core llama.cpp parameters and lifecycle functions.

use std::os::raw::{c_char, c_float};

pub const GGML_TYPE_F16: i32 = 1;
pub const GGML_TYPE_Q8_0: i32 = 8;
pub const GGML_TYPE_Q4_0: i32 = 2;
pub const GGML_BACKEND_DEVICE_TYPE_CPU: i32 = 0;
pub const GGML_BACKEND_DEVICE_TYPE_GPU: i32 = 1;
pub const GGML_BACKEND_DEVICE_TYPE_IGPU: i32 = 2;

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LlamaModelTensorBuftOverride {
    pub pattern: *const c_char,
    pub buft: *const std::ffi::c_void,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LlamaModelParams {
    pub devices: *const usize, // ggml_backend_dev_t*
    pub tensor_buft_overrides: *const LlamaModelTensorBuftOverride,
    pub n_gpu_layers: i32,
    pub split_mode: i32,
    pub load_mode: i32, // enum llama_load_mode (0=none, 1=mmap, 2=mlock, 3=mmap+mlock, 4=direct_io)
    pub lazy_mode: i32, // enum llama_lazy_mode (0=off, 1=auto, 2=on)
    pub main_gpu: i32,
    pub tensor_split: *const f32,
    pub progress_callback: Option<extern "C" fn(f32, *mut std::ffi::c_void) -> bool>,
    pub progress_callback_user_data: *mut std::ffi::c_void,
    pub kv_overrides: *const std::ffi::c_void,
    pub vocab_only: bool,
    pub check_tensors: bool,
    pub use_extra_bufts: bool,
    pub no_host: bool,
    pub no_alloc: bool,
    pub load_mtp: bool,
}

impl LlamaModelParams {
    #[inline]
    pub fn is_mmap(&self) -> bool {
        self.load_mode == 1 || self.load_mode == 3
    }

    #[inline]
    pub fn is_mlock(&self) -> bool {
        self.load_mode == 2 || self.load_mode == 3
    }

    #[inline]
    pub fn set_mmap(&mut self, mmap: bool) {
        let mlock = self.is_mlock();
        self.load_mode = match (mmap, mlock) {
            (true, true) => 3,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 0,
        };
    }

    #[inline]
    pub fn set_mlock(&mut self, mlock: bool) {
        let mmap = self.is_mmap();
        self.load_mode = match (mmap, mlock) {
            (true, true) => 3,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 0,
        };
    }

    /// No GPU at all: an empty device list (llama.cpp uses every device when the list is NULL).
    /// With n_gpu_layers 0 alone llama.cpp still sets up the GPU and takes a little of its memory
    /// (34 MiB for Qwen3-4B on an RTX 3050), which a model placed on the CPU must not take.
    /// True after `set_cpu_only`: no device at all
    pub fn is_cpu_only(&self) -> bool {
        !self.devices.is_null() && unsafe { *self.devices } == 0
    }

    pub fn set_cpu_only(&mut self) {
        static NO_DEVICES: [usize; 1] = [0];
        self.devices = NO_DEVICES.as_ptr();
        self.n_gpu_layers = 0;
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LlamaContextParams {
    pub n_ctx: u32,
    pub n_batch: u32,
    pub n_ubatch: u32,
    pub n_seq_max: u32,
    pub n_rs_seq: u32,
    pub n_outputs_max: u32,
    pub n_outputs_max_per_seq: u32,
    pub n_threads: i32,
    pub n_threads_batch: i32,
    pub ctx_type: i32, // enum llama_context_type
    pub rope_scaling_type: i32,
    pub pooling_type: i32,
    pub attention_type: i32,
    pub flash_attn_type: i32,
    pub rope_freq_base: f32,
    pub rope_freq_scale: f32,
    pub yarn_ext_factor: f32,
    pub yarn_attn_factor: f32,
    pub yarn_beta_fast: f32,
    pub yarn_beta_slow: f32,
    pub yarn_orig_ctx: u32,
    pub cb_eval: *mut std::ffi::c_void, // ggml_backend_sched_eval_callback
    pub cb_eval_user_data: *mut std::ffi::c_void,
    pub type_k: i32,
    pub type_v: i32,
    /// Device cache in bytes for the MoE experts kept in host memory, 0 = off [EXPERIMENTAL]
    pub moe_cache_size: usize,
    /// Share of MoE cache misses computed on the CPU instead of uploaded [EXPERIMENTAL]
    pub moe_cache_cpu_share: f32,
    pub abort_callback: *mut std::ffi::c_void,
    pub abort_callback_data: *mut std::ffi::c_void,

    // Keep the booleans together and at the end of the struct to avoid misalignment during copy-by-value.
    pub embeddings: u8,
    pub offload_kqv: u8,
    pub no_perf: u8,
    pub op_offload: u8,
    pub swa_full: u8,
    pub kv_unified: u8,
    pub _pad: [u8; 2], // Pad to 8-byte boundary for the next pointer

    // [EXPERIMENTAL]
    pub samplers: *mut std::ffi::c_void,
    pub n_samplers: usize,
    pub ctx_other: *mut std::ffi::c_void,
}

/// `struct llama_perf_context_data` (llama.h)
#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct LlamaPerfContextData {
    pub t_start_ms: f64,
    pub t_load_ms: f64,
    pub t_p_eval_ms: f64,
    pub t_eval_ms: f64,
    pub n_p_eval: i32,
    pub n_eval: i32,
    pub n_reused: i32,
    /// Graph reallocations during inference with an unchanged / a changed graph size
    pub n_reallocs_same: i32,
    pub n_reallocs_diff: i32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LlamaChatMessage {
    pub role: *const c_char,
    pub content: *const c_char,
}

extern "C" {
    /// 🚀 Initialize the global llama + ggml backend.
    pub fn llama_backend_init();
    
    /// 🛑 Free the global llama + ggml backend.
    pub fn llama_backend_free();

    /// Sets the function `ggml_abort` calls (with the message) just before it calls `abort()`. It cannot
    /// stop the abort. Returns the previous callback.
    pub fn ggml_set_abort_callback(
        callback: Option<extern "C" fn(*const c_char)>,
    ) -> Option<extern "C" fn(*const c_char)>;

    /// Loads every backend library in `dir_path`: the best CPU variant for this processor and any GPU pack.
    pub fn ggml_backend_load_all_from_path(dir_path: *const c_char);

    /// True when a loaded backend can hold model layers (a GPU pack whose device was found).
    pub fn llama_supports_gpu_offload() -> bool;

    /// Name of a tensor type (`ggml_type`, below `GGML_TYPE_COUNT`): `q4_K`, `tq1_0`, …; may be null
    /// or contain "REMOVED" for a number no longer used.
    pub fn ggml_type_name(kind: i32) -> *const c_char;

    /// First registered device of a type (`GGML_BACKEND_DEVICE_TYPE_*`), null when none.
    pub fn ggml_backend_dev_by_type(kind: i32) -> *mut std::ffi::c_void;

    /// Number of registered devices (CPU, GPUs, accelerators) of the loaded backends.
    pub fn ggml_backend_dev_count() -> usize;
    pub fn ggml_backend_dev_get(index: usize) -> *mut std::ffi::c_void;
    /// `GGML_BACKEND_DEVICE_TYPE_*`
    pub fn ggml_backend_dev_type(device: *mut std::ffi::c_void) -> i32;
    /// Short backend device name, e.g. `MTL0`, `Vulkan0`, `CUDA0`.
    pub fn ggml_backend_dev_name(device: *mut std::ffi::c_void) -> *const c_char;
    /// The device's own name, e.g. `Apple M5`.
    pub fn ggml_backend_dev_description(device: *mut std::ffi::c_void) -> *const c_char;
    /// Free and total bytes (Metal: the recommended working set minus what this process allocated).
    pub fn ggml_backend_dev_memory(device: *mut std::ffi::c_void, free: *mut usize, total: *mut usize);

    /// 🛠️ Get default model parameters.
    pub fn llama_model_default_params() -> LlamaModelParams;

    /// 🛠️ Get default context parameters.
    pub fn llama_context_default_params() -> LlamaContextParams;

    /// 🧬 Load model from file.
    pub fn llama_model_load_from_file(
        path_model: *const c_char,
        params: LlamaModelParams,
    ) -> *mut std::ffi::c_void;

    /// 🧬 Initialize context from model.
    pub fn llama_init_from_model(
        model: *mut std::ffi::c_void,
        params: LlamaContextParams,
    ) -> *mut std::ffi::c_void;

    /// Context size llama.cpp actually created (after its own padding).
    pub fn llama_n_ctx(ctx: *const std::ffi::c_void) -> u32;

    /// Context of one sequence: `n_ctx / n_seq_max` padded to 256 for a non-unified KV, `n_ctx` for a
    /// unified one.
    pub fn llama_n_ctx_seq(ctx: *const std::ffi::c_void) -> u32;

    /// Micro-batch size of the context (tokens computed per graph run).
    pub fn llama_n_ubatch(ctx: *const std::ffi::c_void) -> u32;

    pub fn llama_vocab_bos(vocab: *const std::ffi::c_void) -> i32;
    pub fn llama_model_has_encoder(model: *const std::ffi::c_void) -> bool;
    pub fn llama_model_has_decoder(model: *const std::ffi::c_void) -> bool;
    /// Batch view over `tokens` (positions assigned by llama.cpp); nothing to free.
    pub fn llama_batch_get_one(tokens: *mut i32, n_tokens: i32) -> LlamaBatch;

    /// llama.cpp's own timing counters (needs context param no_perf = false).
    pub fn llama_perf_context(ctx: *const std::ffi::c_void) -> LlamaPerfContextData;

    /// Resets the timing counters of `llama_perf_context`.
    pub fn llama_perf_context_reset(ctx: *mut std::ffi::c_void);

    /// 🗑️ Free model memory.
    pub fn llama_model_free(model: *mut std::ffi::c_void);

    /// Fork-only (`llama.cpp/include/llama-cluaiz.h`, `CLUAIZ_PATCHES.md`): advisory OS prefetch of the
    /// host experts the MoE cache uploads, at most `max_bytes` per upload; 0 = off. Set 0 before `llama_free`.
    pub fn llama_cluaiz_set_moe_prefetch(ctx: *mut std::ffi::c_void, max_bytes: usize);

    /// Fork-only (`llama-cluaiz.h`, `CLUAIZ_PATCHES.md` patch 3): for later model loads on the calling
    /// thread, true leaves the weights mapped in the CPU's default buffer out of the load-time OS prefetch.
    pub fn llama_cluaiz_set_lazy_host_weights(on: bool);

    /// 🔤 Tokenize text.
    pub fn llama_tokenize(
        vocab: *const std::ffi::c_void,
        text: *const c_char,
        text_len: i32,
        tokens: *mut i32,
        n_max_tokens: i32,
        add_special: bool,
        parse_special: bool,
    ) -> i32;

    /// 🧬 Get model vocabulary.
    pub fn llama_model_get_vocab(model: *const std::ffi::c_void) -> *const std::ffi::c_void;
    pub fn llama_vocab_n_tokens(vocab: *const std::ffi::c_void) -> i32;
    /// Borrowed, NUL-terminated spelling of a vocabulary token.
    pub fn llama_vocab_get_text(vocab: *const std::ffi::c_void, token: i32) -> *const c_char;

    /// 🏛️ Initialize a batch for inference.
    pub fn llama_batch_init(n_tokens: i32, embd: i32, n_seq_max: i32) -> LlamaBatch;

    /// 🏛️ Free batch memory.
    pub fn llama_batch_free(batch: LlamaBatch);

    /// `llama_decode` / `llama_encode` with their exceptions as an error (`decode_bridge.cpp`)
    fn cluaiz_decode(ctx: *mut std::ffi::c_void, batch: LlamaBatch, encode: bool, code: *mut i32, error: *mut c_char, size: usize) -> bool;
    // The calls that wait for the device, the same way
    fn cluaiz_free(ctx: *mut std::ffi::c_void, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_synchronize(ctx: *mut std::ffi::c_void, error: *mut c_char, size: usize) -> bool;
    pub(super) fn cluaiz_logits_ith(ctx: *mut std::ffi::c_void, i: i32, out: *mut *mut c_float, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_embeddings_ith(ctx: *mut std::ffi::c_void, i: i32, out: *mut *mut c_float, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_embeddings_seq(ctx: *mut std::ffi::c_void, seq_id: i32, out: *mut *mut c_float, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_memory_clear(mem: *mut std::ffi::c_void, data: bool, error: *mut c_char, size: usize) -> bool;
    // The state of a context or of one sequence, the same way: each call waits for the last decode first
    fn cluaiz_state_save_file(ctx: *mut std::ffi::c_void, path: *const c_char, tokens: *const i32, n_tokens: usize, out: *mut bool, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_state_load_file(ctx: *mut std::ffi::c_void, path: *const c_char, tokens: *mut i32, capacity: usize, n_tokens: *mut usize, out: *mut bool, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_state_seq_save_file(ctx: *mut std::ffi::c_void, path: *const c_char, seq_id: i32, tokens: *const i32, n_tokens: usize, out: *mut usize, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_state_seq_load_file(ctx: *mut std::ffi::c_void, path: *const c_char, seq_id: i32, tokens: *mut i32, capacity: usize, n_tokens: *mut usize, out: *mut usize, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_state_seq_get_size(ctx: *mut std::ffi::c_void, seq_id: i32, flags: u32, out: *mut usize, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_state_seq_get_data(ctx: *mut std::ffi::c_void, data: *mut u8, n_bytes: usize, seq_id: i32, flags: u32, out: *mut usize, error: *mut c_char, size: usize) -> bool;
    fn cluaiz_state_seq_set_data(ctx: *mut std::ffi::c_void, data: *const u8, n_bytes: usize, seq_id: i32, flags: u32, out: *mut usize, error: *mut c_char, size: usize) -> bool;
    /// Actual context pooling enum from the pinned llama.h.
    pub fn llama_pooling_type(ctx: *const std::ffi::c_void) -> i32;
    pub fn llama_model_n_embd_out(model: *const std::ffi::c_void) -> i32;

    pub fn llama_model_n_embd(model: *const std::ffi::c_void) -> i32;
    pub fn llama_model_n_head(model: *const std::ffi::c_void) -> i32;
    pub fn llama_model_n_layer(model: *const std::ffi::c_void) -> i32;
    /// Multi-token-prediction (NextN) layers of the model, 0 when it has none
    pub fn llama_model_n_layer_nextn(model: *const std::ffi::c_void) -> i32;
    pub fn llama_model_is_recurrent(model: *const std::ffi::c_void) -> bool;
    pub fn llama_model_is_hybrid(model: *const std::ffi::c_void) -> bool;
    pub fn llama_model_n_expert(model: *const std::ffi::c_void) -> i32;
    pub fn llama_model_desc(model: *const std::ffi::c_void, buf: *mut c_char, buf_size: usize) -> i32;
    pub fn llama_model_size(model: *const std::ffi::c_void) -> u64;
    pub fn llama_model_n_params(model: *const std::ffi::c_void) -> u64;
    pub fn llama_model_meta_val_str(
        model: *const std::ffi::c_void,
        key: *const c_char,
        buf: *mut c_char,
        buf_size: usize,
    ) -> i32;

    /// 🎲 Industrial Sampler Suite
    pub fn llama_sampler_chain_init(params: LlamaSamplerChainParams) -> *mut std::ffi::c_void;
    pub fn llama_sampler_chain_add(chain: *mut std::ffi::c_void, sampler: *mut std::ffi::c_void);
    pub fn llama_sampler_init_greedy() -> *mut std::ffi::c_void;
    pub fn llama_sampler_init_top_k(k: i32) -> *mut std::ffi::c_void;
    pub fn llama_sampler_init_top_p(p: f32, min_keep: usize) -> *mut std::ffi::c_void;
    pub fn llama_sampler_init_min_p(p: f32, min_keep: usize) -> *mut std::ffi::c_void;
    pub fn llama_sampler_init_temp(t: f32) -> *mut std::ffi::c_void;
    pub fn llama_sampler_init_dist(seed: u32) -> *mut std::ffi::c_void;
    pub fn llama_sampler_init_penalties(
        n_vocab: i32,
        penalty_last_n: i32,
        penalty_repeat: f32,
        penalty_freq: f32,
        penalty_present: f32,
    ) -> *mut std::ffi::c_void;
    /// Adds `bias` to each listed token's logit (llama.h `llama_sampler_init_logit_bias`); the
    /// sampler copies the list, so `logit_bias` only has to live for this call
    pub fn llama_sampler_init_logit_bias(
        n_vocab: i32,
        n_logit_bias: i32,
        logit_bias: *const LlamaLogitBias,
    ) -> *mut std::ffi::c_void;
    pub fn llama_sampler_accept(sampler: *mut std::ffi::c_void, token: i32);
    pub fn llama_sampler_apply(sampler: *mut std::ffi::c_void, cur_p: *mut LlamaTokenDataArray);
    pub fn llama_sampler_free(sampler: *mut std::ffi::c_void);

    /// 🧵 Memory Sequence Management (Signal Stitching)
    pub fn llama_get_memory(ctx: *const std::ffi::c_void) -> *mut std::ffi::c_void;
    pub fn llama_memory_seq_add(mem: *mut std::ffi::c_void, seq_id: i32, p0: i32, p1: i32, delta: i32);
    pub fn llama_memory_seq_cp(mem: *mut std::ffi::c_void, seq_id_src: i32, seq_id_dst: i32, p0: i32, p1: i32);
    pub fn llama_memory_seq_rm(mem: *mut std::ffi::c_void, seq_id: i32, p0: i32, p1: i32) -> bool;
    pub fn llama_memory_seq_pos_max(mem: *mut std::ffi::c_void, seq_id: i32) -> i32;
    /// Smallest position still held for the sequence (-1 = empty); a sliding-window cache drops old ones.
    pub fn llama_memory_seq_pos_min(mem: *mut std::ffi::c_void, seq_id: i32) -> i32;
    /// Whether positions can be moved (`llama_memory_seq_add`); false for SWA / recurrent memory.
    pub fn llama_memory_can_shift(mem: *mut std::ffi::c_void) -> bool;
    /// Sliding attention window of the model (0 = full attention).
    pub fn llama_model_n_swa(model: *const std::ffi::c_void) -> i32;

    /// 🔤 Convert token to piece (string).
    pub fn llama_token_to_piece(
        vocab: *const std::ffi::c_void,
        token: i32,
        buf: *mut c_char,
        length: i32,
        lstrip: i32,
        special: bool,
    ) -> i32;

    /// 🏁 EOS/EOG Detection
    pub fn llama_vocab_is_eog(vocab: *const std::ffi::c_void, token: i32) -> bool;
    pub fn llama_vocab_is_control(vocab: *const std::ffi::c_void, token: i32) -> bool;
    pub fn llama_vocab_get_add_bos(vocab: *const std::ffi::c_void) -> bool;
    pub fn llama_vocab_eos(vocab: *const std::ffi::c_void) -> i32;
    pub fn llama_vocab_eot(vocab: *const std::ffi::c_void) -> i32;
    pub fn llama_vocab_nl(vocab: *const std::ffi::c_void) -> i32;

    /// 🧬 Metadata Extraction
    pub fn llama_model_meta_count(model: *const std::ffi::c_void) -> i32;
    pub fn llama_model_meta_key_by_index(model: *const std::ffi::c_void, i: i32, buf: *mut c_char, buf_size: usize) -> i32;
    pub fn llama_model_meta_val_str_by_index(model: *const std::ffi::c_void, i: i32, buf: *mut c_char, buf_size: usize) -> i32;
    pub fn llama_model_chat_template(model: *const std::ffi::c_void, name: *const c_char) -> *const c_char;
    pub fn llama_chat_apply_template(
        tmpl: *const c_char,
        chat: *const LlamaChatMessage,
        n_msg: usize,
        add_ass: bool,
        buf: *mut c_char,
        length: i32,
    ) -> i32;

    /// 🛑 Logging: Redirect native library logs to avoid TUI noise.
    pub fn llama_log_set(log_callback: Option<LlamaLogCallback>, user_data: *mut std::ffi::c_void);

    /// 🧠 Backend Buffer Types
    pub fn ggml_backend_dev_buffer_type(device: *mut std::ffi::c_void) -> *const std::ffi::c_void;

    pub fn ggml_get_name(tensor: *const std::ffi::c_void) -> *const c_char;

    pub fn llama_chat_extract_thinking_tags(
        model: *const std::ffi::c_void,
        custom_tmpl: *const c_char,
        out_start: *mut c_char,
        max_start_len: usize,
        out_end: *mut c_char,
        max_end_len: usize,
    ) -> bool;

    pub fn llama_chat_apply_template_native(
        model: *const std::ffi::c_void,
        custom_tmpl: *const c_char,
        roles: *const *const c_char,
        contents: *const *const c_char,
        n_messages: usize,
        add_ass: bool,
        enable_thinking: bool,
        buf: *mut c_char,
        buf_size: usize,
    ) -> i32;

    /// Parses the chat templates once (cluaiz fork, common/chat.h). NULL on failure.
    pub fn llama_chat_templates_handle_init(
        model: *const std::ffi::c_void,
        custom_tmpl: *const c_char,
    ) -> *mut std::ffi::c_void;

    pub fn llama_chat_templates_handle_free(handle: *mut std::ffi::c_void);

    /// Same result as llama_chat_apply_template_native, rendered with an already parsed handle.
    pub fn llama_chat_apply_template_handle(
        handle: *const std::ffi::c_void,
        roles: *const *const c_char,
        contents: *const *const c_char,
        n_messages: usize,
        add_ass: bool,
        enable_thinking: bool,
        buf: *mut c_char,
        buf_size: usize,
    ) -> i32;
}

pub type LlamaLogCallback = extern "C" fn(level: i32, text: *const c_char, user_data: *mut std::ffi::c_void);

/// Matches `llama_token_data` in llama.h
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LlamaTokenData {
    pub id: i32,
    pub logit: f32,
    pub p: f32,
}

/// Matches `llama_logit_bias` in llama.h
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LlamaLogitBias {
    pub token: i32,
    pub bias: f32,
}

/// Matches `llama_token_data_array` in llama.h (samplers may move `data`)
#[repr(C)]
#[derive(Debug)]
pub struct LlamaTokenDataArray {
    pub data: *mut LlamaTokenData,
    pub size: usize,
    pub selected: i64,
    pub sorted: bool,
}

/// ✅ Matches `llama_sampler_chain_params` in llama.h exactly.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LlamaSamplerChainParams {
    pub no_perf: bool, // whether to measure performance timings
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LlamaBatch {
    pub n_tokens: i32,
    pub token: *mut i32,
    pub embd: *mut f32,
    pub pos: *mut i32,
    pub n_seq_id: *mut i32,
    pub seq_id: *mut *mut i32,
    pub logits: *mut i8,
}

unsafe impl Send for LlamaModelParams {}
unsafe impl Sync for LlamaModelParams {}
unsafe impl Send for LlamaContextParams {}
unsafe impl Sync for LlamaContextParams {}

/// What `llama_decode` and `llama_encode` return when llama.cpp threw: below -1, a fatal error to every caller
pub const DECODE_THREW: i32 = -100;

/// ⚡ Execute a decode pass. An exception of llama.cpp (a lost GPU, no memory) is logged and returned as
/// `DECODE_THREW`; it does not reach Rust, where it would end the process.
///
/// # Safety
/// As llama.cpp's `llama_decode`: a live context, and a batch whose arrays hold `n_tokens` entries.
pub unsafe fn llama_decode(ctx: *mut std::ffi::c_void, batch: LlamaBatch) -> i32 {
    decode_or_encode(ctx, batch, false)
}

/// The encoder's pass, as `llama_decode`
///
/// # Safety
/// As `llama_decode`.
pub unsafe fn llama_encode(ctx: *mut std::ffi::c_void, batch: LlamaBatch) -> i32 {
    decode_or_encode(ctx, batch, true)
}

unsafe fn decode_or_encode(ctx: *mut std::ffi::c_void, batch: LlamaBatch, encode: bool) -> i32 {
    let mut code = 0;
    let name = if encode { "llama_encode" } else { "llama_decode" };
    if threw(name, |error, size| cluaiz_decode(ctx, batch, encode, &mut code, error, size)) { DECODE_THREW } else { code }
}

/// Waits for the work of the last decode. False when llama.cpp threw: a lost GPU is often noticed only here.
///
/// # Safety
/// A live context of this thread.
pub unsafe fn llama_synchronize(ctx: *mut std::ffi::c_void) -> bool {
    !threw("llama_synchronize", |error, size| cluaiz_synchronize(ctx, error, size))
}

/// 🗑️ Frees a context. False when llama.cpp threw while it waited for the last work: the context is then still
/// there, and what it uses (its model) has to stay too. A lost device cannot give its memory back before the
/// process ends.
///
/// # Safety
/// A live context of this thread; not used again after true.
pub unsafe fn llama_free(ctx: *mut std::ffi::c_void) -> bool {
    !threw("llama_free", |error, size| cluaiz_free(ctx, error, size))
}

/// Hidden state of output `i` (negative counts from the end); needs `embeddings` on the context. Null when
/// there is none or llama.cpp threw.
///
/// # Safety
/// A live context of this thread; the pointer is valid until its next decode.
pub unsafe fn llama_get_embeddings_ith(ctx: *mut std::ffi::c_void, i: i32) -> *mut c_float {
    let mut out = std::ptr::null_mut();
    if threw("llama_get_embeddings_ith", |error, size| cluaiz_embeddings_ith(ctx, i, &mut out, error, size)) { std::ptr::null_mut() } else { out }
}

/// Pooled embedding of a sequence. Null when there is none or llama.cpp threw.
///
/// # Safety
/// As `llama_get_embeddings_ith`.
pub unsafe fn llama_get_embeddings_seq(ctx: *mut std::ffi::c_void, seq_id: i32) -> *mut c_float {
    let mut out = std::ptr::null_mut();
    if threw("llama_get_embeddings_seq", |error, size| cluaiz_embeddings_seq(ctx, seq_id, &mut out, error, size)) { std::ptr::null_mut() } else { out }
}

/// Clears the KV / recurrent memory (data = true also zeroes the buffers). The memory is empty also when
/// llama.cpp threw on the way to the device; the next decode then says that the device is gone.
///
/// # Safety
/// The memory of a live context of this thread.
pub unsafe fn llama_memory_clear(mem: *mut std::ffi::c_void, data: bool) {
    threw("llama_memory_clear", |error, size| cluaiz_memory_clear(mem, data, error, size));
}

/// Saves the whole state of the context with its tokens. False when it could not or llama.cpp threw.
///
/// # Safety
/// A live context of this thread, a NUL-terminated path, `n_tokens` tokens.
pub unsafe fn llama_state_save_file(ctx: *mut std::ffi::c_void, path: *const c_char, tokens: *const i32, n_tokens: usize) -> bool {
    let mut out = false;
    !threw("llama_state_save_file", |error, size| cluaiz_state_save_file(ctx, path, tokens, n_tokens, &mut out, error, size)) && out
}

/// Loads a state of `llama_state_save_file`. False when it could not or llama.cpp threw.
///
/// # Safety
/// A live context of this thread, a NUL-terminated path, room for `capacity` tokens.
pub unsafe fn llama_state_load_file(ctx: *mut std::ffi::c_void, path: *const c_char, tokens: *mut i32, capacity: usize, n_tokens: *mut usize) -> bool {
    let mut out = false;
    !threw("llama_state_load_file", |error, size| cluaiz_state_load_file(ctx, path, tokens, capacity, n_tokens, &mut out, error, size)) && out
}

/// Saves the state of one sequence with its tokens; the bytes written. 0 when it could not or llama.cpp threw.
///
/// # Safety
/// As `llama_state_save_file`.
pub unsafe fn llama_state_seq_save_file(ctx: *mut std::ffi::c_void, path: *const c_char, seq_id: i32, tokens: *const i32, n_tokens: usize) -> usize {
    bytes("llama_state_seq_save_file", |out, error, size| cluaiz_state_seq_save_file(ctx, path, seq_id, tokens, n_tokens, out, error, size))
}

/// Loads a state of `llama_state_seq_save_file`; the bytes read. 0 when it could not or llama.cpp threw.
///
/// # Safety
/// As `llama_state_load_file`.
pub unsafe fn llama_state_seq_load_file(ctx: *mut std::ffi::c_void, path: *const c_char, seq_id: i32, tokens: *mut i32, capacity: usize, n_tokens: *mut usize) -> usize {
    bytes("llama_state_seq_load_file", |out, error, size| cluaiz_state_seq_load_file(ctx, path, seq_id, tokens, capacity, n_tokens, out, error, size))
}

/// Size of one sequence's state; flags 1 = only the part that cannot be rolled back (sliding-window cells), as
/// llama-server's context checkpoints use it. 0 when there is none or llama.cpp threw.
///
/// # Safety
/// A live context of this thread.
pub unsafe fn llama_state_seq_get_size_ext(ctx: *mut std::ffi::c_void, seq_id: i32, flags: u32) -> usize {
    bytes("llama_state_seq_get_size_ext", |out, error, size| cluaiz_state_seq_get_size(ctx, seq_id, flags, out, error, size))
}

/// Copies one sequence's state to `data`; the bytes written. 0 when it could not or llama.cpp threw.
///
/// # Safety
/// A live context of this thread, room for `n_bytes`.
pub unsafe fn llama_state_seq_get_data_ext(ctx: *mut std::ffi::c_void, data: *mut u8, n_bytes: usize, seq_id: i32, flags: u32) -> usize {
    bytes("llama_state_seq_get_data_ext", |out, error, size| cluaiz_state_seq_get_data(ctx, data, n_bytes, seq_id, flags, out, error, size))
}

/// Puts a copied state into a sequence; the bytes read. 0 when it could not or llama.cpp threw.
///
/// # Safety
/// A live context of this thread, `n_bytes` bytes of a state of the same model and layout.
pub unsafe fn llama_state_seq_set_data_ext(ctx: *mut std::ffi::c_void, data: *const u8, n_bytes: usize, seq_id: i32, flags: u32) -> usize {
    bytes("llama_state_seq_set_data_ext", |out, error, size| cluaiz_state_seq_set_data(ctx, data, n_bytes, seq_id, flags, out, error, size))
}

/// The number of bytes a state call answers with, 0 when it threw
fn bytes(name: &str, call: impl FnOnce(*mut usize, *mut c_char, usize) -> bool) -> usize {
    let mut out = 0;
    if threw(name, |error, size| call(&mut out, error, size)) { 0 } else { out }
}

/// Runs a call of a bridge that writes what llama.cpp threw into the buffer it is given and returns false then
/// (`guard.h`). True when it threw; what it said is in the log.
pub(crate) fn threw(name: &str, call: impl FnOnce(*mut c_char, usize) -> bool) -> bool {
    let mut message = [0u8; 512];
    if call(message.as_mut_ptr().cast(), message.len()) {
        return false;
    }
    let text = std::ffi::CStr::from_bytes_until_nul(&message).map(|m| m.to_string_lossy().into_owned()).unwrap_or_default();
    tracing::error!("❌ [Llama-Lib] llama.cpp threw in {name}: {text}");
    true
}
