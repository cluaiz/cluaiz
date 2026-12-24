//! Paired model/projector ownership. Blocking operations belong on runtime workers.

use super::{
    core::NativeLlama,
    media::{CachedChunk, MediaInput, Projector, ProjectorSupport},
};
use anyhow::{bail, Context, Result};
use cluaiz_core::{bytes_to_gib, chat::ChatEnvelope, media::PreparedPart, ActiveUserSettings};
use cluaiz_hw::HardwareProber;
use cluaiz_models::StructuralDNA;
use cluaiz_plan::media_budget::{MediaBudget, MediaRequirements};
use std::{
    ffi::CString,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::SystemTime,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProjectorKey {
    path: PathBuf,
    file_bytes: u64,
    modified: SystemTime,
    threads: i32,
    prefer_gpu: bool,
    weights_bytes: u64,
    workspace_bytes: u64,
    ram_buffer: Option<u64>,
    vram_buffer: Option<u64>,
}

/// Owns a stable text model and a lazily loaded projector. Neither owner is exposed
/// mutably, so model replacement cannot leave the projector pointing at a freed model.
pub struct NativeSession {
    // Rust drops fields in declaration order: projector BEFORE the text model.
    projector: Option<Projector>,
    llama: NativeLlama,
    key: Option<ProjectorKey>,
    budget: Option<MediaBudget>,
    /// VRAM a GPU projector took since it was loaded: its weights at load, then what each encode
    /// added (compute buffers stay allocated after the first encode, warmup is off). The request
    /// check subtracts it from the load estimate, so the projector's own memory is not charged twice.
    projector_vram_held: u64,
    skip_reasoning: Option<Arc<AtomicBool>>,
    /// The running request's stop flag (see `StreamOptions::cancel`)
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<cluaiz_core::processing::ProcessingReporter>,
    /// What the KV cache holds after the last media generation (text tokens and encoded media by
    /// content id), so the next media turn re-encodes only what changed. Empty = nothing reusable.
    media_cache: Vec<CachedChunk>,
}

impl NativeSession {
    pub fn set_processing_progress(
        &mut self,
        progress: Option<cluaiz_core::processing::ProcessingReporter>,
    ) {
        self.progress = progress;
    }
    /// Bound only while this request owns the serialized native generation worker.
    pub fn set_reasoning_control(&mut self, signal: Option<Arc<AtomicBool>>) {
        self.skip_reasoning = signal;
    }

    /// Bound only while this request owns the serialized native generation worker.
    pub fn set_cancel_control(&mut self, signal: Option<Arc<AtomicBool>>) {
        self.cancel = signal;
    }

    /// Loaded context size used by request budgets.
    pub fn context_tokens(&self) -> u32 {
        self.llama.n_ctx
    }

    /// Actual placement after native load fallback.
    pub fn gpu_layers(&self) -> i32 {
        self.llama.n_gpu_layers_loaded
    }

    /// Native timings captured after generation completes.
    pub fn timings(&self) -> super::core::GenerationTimings {
        self.llama.timings()
    }

    /// Thinking report for the most recent generation.
    pub fn thinking_report(&self) -> Option<super::core::ThinkingReport> {
        self.llama.slot(super::context::FIRST_SLOT).last_thinking.clone()
    }

    /// Context report for the most recent generation.
    pub fn context_report(&self) -> Option<super::core::ContextReport> {
        self.llama.slot(super::context::FIRST_SLOT).last_context.clone()
    }

    /// The vocabulary, for counting tokens outside the generation lock. Valid while this session
    /// lives: the host clears its copy before dropping the session.
    pub fn vocab(&self) -> super::VocabHandle {
        // SAFETY: the model is loaded for this session's whole life; the call only reads it.
        super::VocabHandle::new(unsafe { crate::ffi::llama_cpp::llama_model_get_vocab(self.llama.model_ptr) })
    }

    /// Native model description without exposing its pointers.
    pub fn describe(&self) -> (String, u64, u64) {
        self.llama.describe()
    }

    /// Parse template tags while retaining the paired model's lifetime.
    pub fn thinking_tags(&self, template: Option<&str>) -> (Option<String>, Option<String>) {
        super::templater::extract_thinking_tags_native(self.llama.model_ptr, template)
    }

    /// The model drafts with MTP (its drafter follows one sequence: such requests run alone)
    pub fn has_mtp(&self) -> bool {
        self.llama.mtp.is_some()
    }

    /// Slots (KV sequences) of the loaded context (`serving.slots` at load)
    pub fn slots(&self) -> u32 {
        self.llama.n_slots
    }

    /// A request alone on the model uses the first slot with the host's token list: the shared steps'
    /// list of that slot no longer describes its KV
    fn forget_first_slot(&mut self) {
        let slot = self.llama.slot_mut(super::context::FIRST_SLOT);
        slot.tokens.clear();
        slot.prompt.clear();
    }

    /// Shared steps (`batch`): free slots for new requests
    pub fn batch_free(&self, scheduler: &super::batch::Scheduler) -> usize {
        scheduler.free(&self.llama)
    }

    /// Shared steps: puts requests into free slots (`batch_step` reads their prompts)
    pub fn batch_admit(&mut self, scheduler: &mut super::batch::Scheduler, dna: &StructuralDNA, jobs: Vec<super::batch::Job>) {
        if jobs.is_empty() {
            return;
        }
        // The first slot's KV changes: a media layout kept for it no longer holds
        self.media_cache.clear();
        // SAFETY: the session owns a loaded model and context for its whole life; the host keeps the
        // same session for as long as the scheduler has requests (`batch::Queue::exclusive` before unload).
        unsafe { scheduler.admit(&mut self.llama, dna, jobs) }
    }

    /// Shared steps: the next token of every generating request and a piece of one prompt
    pub fn batch_step(&mut self, scheduler: &mut super::batch::Scheduler, dna: &StructuralDNA) {
        // SAFETY: as in `batch_admit`.
        unsafe { scheduler.step(&mut self.llama, dna) }
    }

    /// Text generation keeps the existing prefill/prefix-cache behavior.
    pub fn stream_text(
        &mut self,
        prompt: &str,
        max_tokens: usize,
        dna: &StructuralDNA,
        cached: &[i32],
        callback: cluaiz_core::contracts::StreamCallback,
    ) -> Result<Vec<i32>> {
        // The text path keeps its own token list of the KV; a media layout no longer describes it
        self.media_cache.clear();
        self.forget_first_slot();
        super::stream::stream_tokens_with_media(
            &mut self.llama,
            prompt,
            max_tokens,
            dna,
            cached,
            callback,
            super::stream::StreamOptions {
                media: None,
                skip_reasoning: self.skip_reasoning.as_deref(),
                cancel: self.cancel.as_deref(),
                seq_id: super::context::FIRST_SLOT,
            },
        )
    }

    /// Saves the KV cache (sequence 0) to `<base>.kv` with what it holds: the text token list, or for a
    /// media chat its chunk layout in `<base>.layout.json` (llama-server's slot save). Returns the bytes.
    pub fn save_memory(&self, base: &Path, tokens: &[i32]) -> Result<u64> {
        let kv = base.with_extension("kv");
        let layout = base.with_extension("layout.json");
        let c_path = CString::new(kv.to_string_lossy().as_bytes())?;
        // SAFETY: live context; the token slice outlives the call, which copies it into the file.
        let written = unsafe {
            crate::ffi::llama_cpp::llama_state_seq_save_file(
                self.llama.ctx_ptr,
                c_path.as_ptr(),
                0,
                tokens.as_ptr(),
                tokens.len(),
            )
        };
        if written == 0 {
            bail!(
                "llama.cpp could not save the session KV to {}",
                kv.display()
            );
        }
        if self.media_cache.is_empty() {
            let _ = std::fs::remove_file(&layout);
        } else {
            std::fs::write(&layout, serde_json::to_vec(&self.media_cache)?)?;
        }
        // The newest sliding-window checkpoint, so a restored chat can restart before its last answer
        let checkpoint = base.with_extension("ckpt");
        match self.llama.slot(super::context::FIRST_SLOT).checkpoints.last() {
            Some(c) => {
                let mut bytes = c.n_tokens.to_le_bytes().to_vec();
                bytes.extend_from_slice(&c.data);
                std::fs::write(&checkpoint, bytes)?;
            }
            None => {
                let _ = std::fs::remove_file(&checkpoint);
            }
        }
        Ok(written as u64)
    }

    /// Restores a KV cache saved by `save_memory` into sequence 0 and returns its text token list
    /// (empty for a media chat, whose chunk layout is restored instead). On failure the KV is empty.
    pub fn restore_memory(&mut self, base: &Path) -> Result<Vec<i32>> {
        let kv = base.with_extension("kv");
        let layout = base.with_extension("layout.json");
        let c_path = CString::new(kv.to_string_lossy().as_bytes())?;
        let mut tokens = vec![0_i32; self.llama.n_ctx as usize];
        let mut count = 0_usize;
        // SAFETY: live context; the output buffer holds n_ctx tokens, the most a sequence can have.
        let read = unsafe {
            let memory = crate::ffi::llama_cpp::llama_get_memory(self.llama.ctx_ptr);
            crate::ffi::llama_cpp::llama_memory_seq_rm(memory, 0, -1, -1);
            crate::ffi::llama_cpp::llama_state_seq_load_file(
                self.llama.ctx_ptr,
                c_path.as_ptr(),
                0,
                tokens.as_mut_ptr(),
                tokens.len(),
                &mut count,
            )
        };
        self.media_cache.clear();
        self.llama.slot_mut(super::context::FIRST_SLOT).checkpoints.clear();
        if read == 0 {
            bail!(
                "llama.cpp could not restore the session KV from {}",
                kv.display()
            );
        }
        if let Ok(bytes) = std::fs::read(base.with_extension("ckpt")) {
            if bytes.len() > 4 {
                let n_tokens = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                self.llama.slot_mut(super::context::FIRST_SLOT).checkpoints.push(super::context::Checkpoint {
                    n_tokens,
                    data: bytes[4..].to_vec(),
                });
            }
        }
        tokens.truncate(count);
        if layout.exists() {
            self.media_cache = serde_json::from_slice(&std::fs::read(&layout)?)?;
            tokens.clear();
        }
        Ok(tokens)
    }

    /// Benchmark owns and clears the same model context as generation.
    pub fn bench(
        &mut self,
        prompt: usize,
        generated: usize,
        repetitions: usize,
    ) -> Result<Vec<u64>> {
        self.media_cache.clear();
        self.llama.bench(prompt, generated, repetitions)
    }

    /// Backend-validated asset identity, absent until initialization succeeds.
    pub fn projector_path(&self) -> Option<&Path> {
        self.key.as_ref().map(|key| key.path.as_path())
    }

    /// Takes exclusive ownership of an already initialized model/context.
    pub fn new(llama: NativeLlama) -> Result<Self> {
        if llama.model_ptr.is_null() || llama.ctx_ptr.is_null() {
            bail!("Paired session requires an initialized model/context");
        }
        Ok(Self {
            projector: None,
            llama,
            key: None,
            budget: None,
            projector_vram_held: 0,
            skip_reasoning: None,
            cancel: None,
            progress: None,
            media_cache: Vec::new(),
        })
    }

    /// Load/reuse with caller-supplied estimates. File size is a lower bound, not an
    /// estimate of native tensor expansion. Probe live memory only AFTER dropping an old projector.
    pub fn ensure_projector(
        &mut self,
        path: &Path,
        needs: MediaRequirements,
        settings: &ActiveUserSettings,
        prefer_gpu: bool,
    ) -> Result<ProjectorSupport> {
        settings
            .media
            .limits
            .check_decoded_bytes(needs.decoded_bytes)?;
        self.llama.interrupt_signal.store(false, Ordering::Release);
        let path = std::fs::canonicalize(path).context("Projector file is unavailable")?;
        let metadata = std::fs::metadata(&path)?;
        if !metadata.is_file() || metadata.len() == 0 || needs.weights_bytes < metadata.len() {
            bail!("Projector weight estimate must cover a non-empty regular file");
        }
        let c_path = CString::new(
            path.to_str()
                .context("Native projector path must be UTF-8")?,
        )?;
        let mut hw = HardwareProber::current();
        let threads = settings
            .optimization
            .resolved_threads(hw.cpu.physical_cores)
            .1;
        let prefer_gpu = prefer_gpu && super::gpu_offload_available();
        let key = ProjectorKey {
            path,
            file_bytes: metadata.len(),
            modified: metadata.modified()?,
            threads,
            prefer_gpu,
            weights_bytes: needs.weights_bytes,
            workspace_bytes: needs.workspace_bytes,
            ram_buffer: settings.optimization.custom_ram_buffer_gb.map(f64::to_bits),
            vram_buffer: settings
                .optimization
                .custom_vram_buffer_gb
                .map(f64::to_bits),
        };
        if self.key.as_ref() == Some(&key) {
            if let Some(projector) = &self.projector {
                let (ram, vram) = HardwareProber::probe_live_memory();
                hw.memory.available_gb = bytes_to_gib(ram);
                let vram_ok = match self.check_request_vram(vram) {
                    Ok(()) => true,
                    Err(error) => {
                        // Free VRAM fell below what the resident encoder may still need (another
                        // model or app took it): plan the projector again, as for RAM below, so it
                        // can move to the CPU instead of refusing every later request.
                        tracing::info!("Reclaiming idle GPU projector before media admission: {error}");
                        false
                    }
                };
                if vram_ok
                    && cluaiz_plan::media_budget::check_request_ram(
                        needs.workspace_bytes,
                        needs.decoded_bytes,
                        &hw,
                        settings,
                    )
                    .is_ok()
                {
                    if let Some(p) = &self.progress {
                        p.emit(
                            cluaiz_core::processing::ProcessingStage::ProjectorLoading,
                            cluaiz_core::processing::ProcessingState::Reused,
                            None,
                            None,
                        );
                    }
                    return Ok(projector.support());
                }
                // Only the idle encoder is reclaimed under pressure; the chat plan/model stays intact.
                tracing::info!(
                    free_bytes = ram,
                    "Reclaiming idle projector before media admission"
                );
            }
        }
        self.unload_projector();
        // A zero/unknown live query must not reuse cached free memory for a new allocation.
        let (ram, vram) = HardwareProber::probe_live_memory();
        hw.memory.available_bytes = ram;
        hw.memory.available_gb = bytes_to_gib(ram);
        if let Some(gpu) = hw.gpus.first_mut() {
            gpu.vram_free_bytes = vram;
            gpu.vram_available_gb = bytes_to_gib(vram);
        }
        let budget = MediaBudget::plan(needs, &hw, settings, prefer_gpu)?;
        if let Some(p) = &self.progress {
            p.emit(
                cluaiz_core::processing::ProcessingStage::ProjectorLoading,
                cluaiz_core::processing::ProcessingState::Running,
                None,
                None,
            );
        }
        let projector = Projector::load(&self.llama, &c_path, budget.placement(), threads)?;
        let gpu = budget.placement() == cluaiz_plan::media_budget::ProjectorPlacement::Gpu;
        let held = if gpu {
            vram.saturating_sub(HardwareProber::probe_live_memory().1)
        } else {
            0
        };
        tracing::info!(
            placement = ?budget.placement(),
            free_vram_before_mib = vram / cluaiz_core::MIB,
            taken_by_load_mib = held / cluaiz_core::MIB,
            weights_mib = needs.weights_bytes / cluaiz_core::MIB,
            workspace_mib = needs.workspace_bytes / cluaiz_core::MIB,
            buffer_mib = budget.device_buffer_bytes() / cluaiz_core::MIB,
            "Projector loaded"
        );
        if let Some(p) = &self.progress {
            p.emit(
                cluaiz_core::processing::ProcessingStage::ProjectorLoading,
                cluaiz_core::processing::ProcessingState::Completed,
                None,
                None,
            );
        }
        let after = std::fs::metadata(&key.path)?;
        if after.len() != key.file_bytes || after.modified()? != key.modified {
            bail!("Projector file changed during loading; retry with fresh estimates");
        }
        let support = projector.support();
        self.projector = Some(projector);
        self.key = Some(key);
        self.budget = Some(budget);
        self.projector_vram_held = held;
        Ok(support)
    }

    /// Clear projector identity and cost along with the native owner; keeps the model loaded.
    pub fn unload_projector(&mut self) {
        self.projector = None;
        self.key = None;
        self.budget = None;
        self.projector_vram_held = 0;
    }

    /// Live VRAM check for a request on a GPU projector (a CPU projector passes). The load plan
    /// asked for weights + workspace + buffer free; what the projector already took since then
    /// (`projector_vram_held`) is out of the live free VRAM and is not asked for again.
    fn check_request_vram(&self, vram: u64) -> Result<()> {
        let (Some(key), Some(budget)) = (&self.key, self.budget) else {
            bail!("Media projector is not loaded");
        };
        if budget.placement() != cluaiz_plan::media_budget::ProjectorPlacement::Gpu {
            return Ok(());
        }
        let estimate = key
            .weights_bytes
            .checked_add(key.workspace_bytes)
            .context("Media weight/workspace estimate overflow")?;
        let needed = estimate
            .saturating_sub(self.projector_vram_held)
            .checked_add(budget.device_buffer_bytes())
            .context("Media VRAM estimate overflow")?;
        if needed > vram {
            bail!(
                "Insufficient live VRAM for media request workspace: needed_mib={}, free_mib={}, held_by_projector_mib={}, buffer_mib={}",
                needed / cluaiz_core::MIB,
                vram / cluaiz_core::MIB,
                self.projector_vram_held / cluaiz_core::MIB,
                budget.device_buffer_bytes() / cluaiz_core::MIB
            );
        }
        Ok(())
    }

    /// Queries captured from the loaded encoder; does not imply a wired API route.
    pub fn projector_support(&self) -> Option<ProjectorSupport> {
        self.projector.as_ref().map(Projector::support)
    }

    /// Estimate used for the current projector, absent after unload/failure.
    pub fn media_budget(&self) -> Option<MediaBudget> {
        self.budget
    }

    /// May be retained by a cancellation controller without sharing native encoder state.
    pub fn interrupt_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.llama.interrupt_signal)
    }

    /// Generate from actual prepared media using native template/encoder and the existing
    /// sampler loop. The KV prefix of the previous media turn (text and encoded media matched by
    /// content id, as llama-server does) is reused; only what changed is encoded and processed.
    pub fn stream_prepared(
        &mut self,
        request: ChatEnvelope<Vec<PreparedPart>>,
        max_tokens: usize,
        dna: &StructuralDNA,
        settings: &ActiveUserSettings,
        mut callback: Box<dyn FnMut(String) -> bool + Send + 'static>,
    ) -> Result<()> {
        if self.progress.as_ref().is_some_and(|p| p.cancelled()) {
            bail!("Media request cancelled before execution");
        }
        let limits = settings.media.limits;
        let workspace = self
            .key
            .as_ref()
            .context("Media projector is not loaded")?
            .workspace_bytes;
        let additional = MediaInput::additional_bytes(
            &request,
            self.projector_support()
                .context("Media projector is not loaded")?,
            limits,
        )?;
        let mut live = HardwareProber::current();
        let (ram, vram) = HardwareProber::probe_live_memory();
        live.memory.available_gb = bytes_to_gib(ram);
        cluaiz_plan::media_budget::check_request_ram(workspace, additional, &live, settings)?;
        self.check_request_vram(vram)?;
        let gpu = self
            .budget
            .is_some_and(|b| b.placement() == cluaiz_plan::media_budget::ProjectorPlacement::Gpu);
        self.llama.interrupt_signal.store(false, Ordering::Release);
        let projector = self
            .projector
            .as_mut()
            .context("Media projector is not loaded")?;
        let (text, mut media) = MediaInput::prepare(request, projector.support(), limits)?;
        media.progress = self.progress.clone();
        media.cached = std::mem::take(&mut self.media_cache);
        // Media runs alone in the first slot: the shared steps' token list of it no longer holds
        let first = self.llama.slot_mut(super::context::FIRST_SLOT);
        first.tokens.clear();
        first.prompt.clear();
        let prompt = serde_json::to_string(&text)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let consumer_stop = Arc::clone(&stopped);
        let result = super::stream::stream_tokens_with_media(
            &mut self.llama,
            &prompt,
            max_tokens,
            dna,
            &[],
            Box::new(move |piece| {
                let keep_going = callback(piece);
                if !keep_going {
                    consumer_stop.store(true, Ordering::Release);
                }
                keep_going
            }),
            super::stream::StreamOptions {
                media: Some((&mut media, projector)),
                skip_reasoning: self.skip_reasoning.as_deref(),
                cancel: self.cancel.as_deref(),
                seq_id: super::context::FIRST_SLOT,
            },
        );
        if gpu {
            // What this request left allocated: compute buffers grow with the image size and stay
            let grown = vram.saturating_sub(HardwareProber::probe_live_memory().1);
            let cap = self
                .key
                .as_ref()
                .map_or(0, |k| k.weights_bytes.saturating_add(k.workspace_bytes));
            self.projector_vram_held = self.projector_vram_held.saturating_add(grown).min(cap);
            tracing::info!(
                free_vram_before_mib = vram / cluaiz_core::MIB,
                grown_mib = grown / cluaiz_core::MIB,
                held_by_projector_mib = self.projector_vram_held / cluaiz_core::MIB,
                "Media request on the GPU projector"
            );
        }
        let too_large = result
            .as_ref()
            .err()
            .is_some_and(|e| e.is::<super::core::ContextExceeded>());
        if too_large {
            // Refused before the KV was touched: the previous turn stays cached for the next request
            self.media_cache = std::mem::take(&mut media.cached);
        } else if result.is_err()
            || stopped.load(Ordering::Acquire)
            || self.llama.interrupt_signal.load(Ordering::Acquire)
        {
            // SAFETY: exclusive live model/context; an incomplete media turn is never reused.
            unsafe {
                crate::ffi::llama_cpp::llama_memory_clear(
                    crate::ffi::llama_cpp::llama_get_memory(self.llama.ctx_ptr),
                    true,
                );
            }
        }
        let history = result?;
        if stopped.load(Ordering::Acquire) || self.llama.interrupt_signal.load(Ordering::Acquire) {
            bail!("Media generation cancelled/stopped by consumer");
        }
        // The KV now holds the prompt layout plus the answer tokens that were decoded
        if let Some(report) = &self.llama.slot(super::context::FIRST_SLOT).last_context {
            let decoded = report.n_tokens.saturating_sub(report.prompt_tokens);
            let start = media.prompt_text_tokens.min(history.len());
            let end = (start + decoded).min(history.len());
            self.media_cache = media.cached_after(&history[start..end]);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
