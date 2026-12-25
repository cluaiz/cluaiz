//! Faults for the tests of a model process (`runner`), in debug builds only: `CLUAIZ_FAULT` names one and a
//! prompt with the word `FAULT-NOW` sets it off. A release build has none of this.

/// Called when llama.cpp has the model in memory and the load is not finished. `CLUAIZ_FAULT=abort_load:<file>`
/// aborts there once: it removes the file first, so the next load works.
#[cfg(debug_assertions)]
pub(crate) fn loading() {
    let fault = std::env::var("CLUAIZ_FAULT").unwrap_or_default();
    if fault.strip_prefix("abort_load:").is_some_and(|file| std::fs::remove_file(file).is_ok()) {
        abort();
    }
}

#[cfg(not(debug_assertions))]
#[inline(always)]
pub(crate) fn loading() {}

/// The fault of one request
#[cfg(debug_assertions)]
pub(crate) struct Fault {
    kind: Option<String>,
    pieces: usize,
}

#[cfg(debug_assertions)]
impl Fault {
    /// `abort_start`: llama.cpp's own `ggml_abort` before the request runs
    pub(crate) fn of(prompt: &str) -> Self {
        let kind = prompt.contains("FAULT-NOW").then(|| std::env::var("CLUAIZ_FAULT").ok()).flatten();
        if kind.as_deref() == Some("abort_start") {
            abort();
        }
        Self { kind, pieces: 0 }
    }

    /// Called for each piece of text. `abort_mid`: the abort after 5 pieces; `fault_mid`: a write to address 0
    /// there; `rust_abort_mid`: Rust's own abort there; `print`: a C `printf` to the standard output at every
    /// piece, as a native library may do
    pub(crate) fn piece(&mut self) {
        self.pieces += 1;
        match self.kind.as_deref() {
            Some("abort_mid") if self.pieces > 5 => abort(),
            // SAFETY: none; this ends the process, as a broken driver does
            Some("fault_mid") if self.pieces > 5 => drop(unsafe { libc::memset(std::hint::black_box(std::ptr::null_mut()), 1, 1) }),
            Some("rust_abort_mid") if self.pieces > 5 => std::process::abort(),
            Some("print") => {
                // SAFETY: a constant C string; flushed so it goes out between two messages
                unsafe {
                    libc::printf(c"CUDA: a stray print\n".as_ptr());
                    libc::fflush(std::ptr::null_mut());
                }
            }
            _ => {}
        }
    }
}

#[cfg(debug_assertions)]
fn abort() -> ! {
    extern "C" {
        fn ggml_abort(file: *const std::ffi::c_char, line: std::ffi::c_int, text: *const std::ffi::c_char, ...) -> !;
    }
    // SAFETY: constant C strings; it does not return
    unsafe { ggml_abort(c"fault.rs".as_ptr(), 0, c"a fault set off by a test".as_ptr()) }
}

#[cfg(not(debug_assertions))]
pub(crate) struct Fault;

#[cfg(not(debug_assertions))]
impl Fault {
    #[inline(always)]
    pub(crate) fn of(_prompt: &str) -> Self {
        Self
    }

    #[inline(always)]
    pub(crate) fn piece(&mut self) {}
}
