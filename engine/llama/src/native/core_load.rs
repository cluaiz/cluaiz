//! Loading a model into `NativeLlama` and the calls that run on a loaded context (prompt cache,
//! prefill, streaming): moved here from `core.rs` unchanged.

use super::*;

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
            // The decode only hands the work over: the device can fail until the wait is over
            if llama_cpp::llama_decode(self.ctx_ptr, batch) != 0 || !llama_cpp::llama_synchronize(self.ctx_ptr) {
                warn!("⚠️ [Native-Llama] Warmup decode failed; the first message will pay the warmup cost");
            }
            llama_cpp::llama_memory_clear(llama_cpp::llama_get_memory(self.ctx_ptr), true);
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
    pub(super) fn clear_moe_prefetch(&mut self) {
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
                if !llama_cpp::llama_free(self.ctx_ptr) {
                    return Err(anyhow::anyhow!("Context Resize Failure: the device failed"));
                }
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
