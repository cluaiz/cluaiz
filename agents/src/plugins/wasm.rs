//! Runs a WebAssembly plugin (`cluaiz-tools/plugins/*`) inside the Engine.
//!
//! The plugin exports `memory`, `allocate(len) -> ptr`, and `execute_cel(ptr, len) -> u64`, whose
//! result is `(ptr << 32) | len` of its JSON answer. It reaches nothing outside its own memory
//! except the host functions below: no files and no other programs. The network is reached only
//! through `http_fetch`, under the rules in [`super::net`].

use anyhow::{anyhow, Result};
use std::path::Path;
use std::sync::LazyLock;
use wasmtime::{Caller, Config, Engine, Extern, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

use super::net::NetAccess;

/// Most instructions one call may run: a loop that never ends becomes an error
const FUEL: u64 = 2_000_000_000;
/// Memory of one call, when the manifest does not name less
const MAX_MEMORY_BYTES: usize = 256 * 1024 * 1024;

static ENGINE: LazyLock<Result<Engine, String>> = LazyLock::new(|| {
    let mut config = Config::new();
    config.consume_fuel(true);
    Engine::new(&config).map_err(|e| e.to_string())
});

/// What one call holds: its memory limit and what it may reach
struct HostState {
    limits: StoreLimits,
    net: NetAccess,
}

pub fn run_file(path: &Path, payload: &[u8], max_memory_mb: Option<u64>, net: NetAccess) -> Result<Vec<u8>> {
    run(&std::fs::read(path)?, payload, max_memory_mb, net)
}

/// What one module call may use (an automation's `code` step names its own)
#[derive(Debug, Clone)]
pub struct Budget {
    /// The exported function: `(ptr, len) -> (answer_ptr << 32) | answer_len`
    pub function: String,
    pub memory_bytes: usize,
    pub fuel: u64,
}

/// Why a module call failed
#[derive(Debug)]
pub enum ModuleError {
    /// Out of fuel or memory
    Limit(String),
    /// Not a module, a missing export, a trap, a bad answer address
    Failed(String),
}

impl std::fmt::Display for ModuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModuleError::Limit(m) | ModuleError::Failed(m) => f.write_str(m),
        }
    }
}

/// Runs `budget.function` of a module with `payload` as its input; the same host functions and
/// network rules as plugins
pub fn run_module(wasm: &[u8], payload: &[u8], budget: &Budget, net: NetAccess) -> Result<Vec<u8>, ModuleError> {
    run_budget(wasm, payload, &budget.function, budget.memory_bytes.min(MAX_MEMORY_BYTES), budget.fuel, net).map_err(|error| {
        let out_of_fuel = error.chain().any(|e| e.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::OutOfFuel));
        let text = format!("{error:#}");
        if out_of_fuel || text.contains("all fuel consumed") {
            ModuleError::Limit(format!("the module ran out of fuel (more than {} instructions)", budget.fuel))
        } else if text.contains("memory") && (text.contains("limit") || text.contains("grow") || text.contains("minimum")) {
            ModuleError::Limit(format!("the module needs more memory than allowed ({} bytes)", budget.memory_bytes))
        } else {
            ModuleError::Failed(text)
        }
    })
}

/// `http_fetch(ptr, len) -> (ptr << 32) | len`: the request and the answer are JSON in the plugin's memory
fn http_fetch(mut caller: Caller<'_, HostState>, start: i32, length: u32) -> Result<u64> {
    let memory = caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| anyhow!("The plugin has no 'memory'"))?;
    let request = memory
        .data(&caller)
        .get(start as u32 as usize..)
        .and_then(|rest| rest.get(..length as usize))
        .ok_or_else(|| anyhow!("The plugin gave a request outside its memory"))?
        .to_vec();
    let answer = caller.data_mut().net.fetch(&request).to_string().into_bytes();
    let allocate = caller
        .get_export("allocate")
        .and_then(Extern::into_func)
        .ok_or_else(|| anyhow!("The plugin has no 'allocate'"))?
        .typed::<u32, i32>(&caller)?;
    let at = allocate.call(&mut caller, answer.len() as u32)?;
    memory.write(&mut caller, at as u32 as usize, &answer)?;
    Ok((u64::from(at as u32) << 32) | answer.len() as u64)
}

fn run(wasm: &[u8], payload: &[u8], max_memory_mb: Option<u64>, net: NetAccess) -> Result<Vec<u8>> {
    let memory_limit = max_memory_mb
        .map_or(MAX_MEMORY_BYTES, |mb| (mb as usize).saturating_mul(1024 * 1024).min(MAX_MEMORY_BYTES));
    run_budget(wasm, payload, "execute_cel", memory_limit, FUEL, net)
}

fn run_budget(wasm: &[u8], payload: &[u8], function: &str, memory_limit: usize, fuel: u64, net: NetAccess) -> Result<Vec<u8>> {
    let engine = ENGINE.as_ref().map_err(|e| anyhow!("WebAssembly is not available: {e}"))?;
    let module = Module::new(engine, wasm).map_err(|e| anyhow!("Not a valid WebAssembly plugin: {e}"))?;
    let limits: StoreLimits = StoreLimitsBuilder::new().memory_size(memory_limit).build();
    let mut store = Store::new(engine, HostState { limits, net });
    store.limiter(|state| &mut state.limits);
    store.set_fuel(fuel).map_err(|e| anyhow!("{e}"))?;

    let mut linker: Linker<HostState> = Linker::new(engine);
    linker
        // The time and the operating system's name are always available: they are not permissions
        .func_wrap("cluaiz", "now_utc_ms", || -> i64 {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64)
        })
        .map_err(|e| anyhow!("{e}"))?;
    linker
        .func_wrap("cluaiz", "os_platform", || -> i32 {
            if cfg!(target_os = "windows") {
                1
            } else if cfg!(target_os = "macos") {
                2
            } else if cfg!(target_os = "linux") {
                3
            } else {
                0
            }
        })
        .map_err(|e| anyhow!("{e}"))?;
    linker
        .func_wrap("cluaiz", "utc_offset_minutes", || -> i32 { chrono::Local::now().offset().local_minus_utc() / 60 })
        .map_err(|e| anyhow!("{e}"))?;
    linker.func_wrap("cluaiz", "http_fetch", http_fetch).map_err(|e| anyhow!("{e}"))?;

    let instance = linker
        .instantiate(&mut store, &module)
        .map_err(|e| anyhow!("The plugin could not start: {e}"))?;
    let allocate = instance
        .get_typed_func::<u32, i32>(&mut store, "allocate")
        .map_err(|e| anyhow!("The plugin has no 'allocate': {e}"))?;
    let execute = instance
        .get_typed_func::<(i32, u32), u64>(&mut store, function)
        .map_err(|e| anyhow!("The plugin has no '{function}': {e}"))?;
    let memory = instance
        .get_memory(&mut store, "memory")
        .ok_or_else(|| anyhow!("The plugin has no 'memory'"))?;

    let length = u32::try_from(payload.len()).map_err(|_| anyhow!("The input is too large"))?;
    let input = allocate.call(&mut store, length).map_err(|e| anyhow!("The plugin failed: {e:#}"))?;
    memory
        .write(&mut store, input as u32 as usize, payload)
        .map_err(|e| anyhow!("The plugin gave a bad input address: {e}"))?;
    let result = execute.call(&mut store, (input, length)).map_err(|e| anyhow!("The plugin failed: {e:#}"))?;

    let (start, length) = ((result >> 32) as usize, (result & 0xFFFF_FFFF) as usize);
    let answer = start
        .checked_add(length)
        .and_then(|end| memory.data(&store).get(start..end))
        .ok_or_else(|| anyhow!("The plugin gave an answer outside its memory"))?;
    Ok(answer.to_vec())
}

#[cfg(test)]
mod tests {
    use super::{run as run_with, NetAccess};
    use anyhow::Result;

    fn run(wasm: &[u8], payload: &[u8], max_memory_mb: Option<u64>) -> Result<Vec<u8>> {
        run_with(wasm, payload, max_memory_mb, NetAccess::none())
    }

    /// Echoes its input; `now_utc_ms` is called so the host functions are linked
    const ECHO: &str = r#"(module
        (import "cluaiz" "now_utc_ms" (func $now (result i64)))
        (memory (export "memory") 1)
        (func (export "allocate") (param i32) (result i32) i32.const 1024)
        (func (export "execute_cel") (param $p i32) (param $l i32) (result i64)
            call $now drop
            local.get $p i64.extend_i32_u i64.const 32 i64.shl
            local.get $l i64.extend_i32_u i64.or))"#;

    fn wasm(text: &str) -> Vec<u8> {
        wat::parse_str(text).unwrap()
    }

    #[test]
    fn a_plugin_answers_through_its_memory() {
        assert_eq!(run(&wasm(ECHO), br#"{"a":1}"#, None).unwrap(), br#"{"a":1}"#);
    }

    #[test]
    fn a_plugin_reaches_http_fetch_and_is_refused_without_the_permission() {
        // Hands its input to http_fetch and answers with what comes back
        let caller = r#"(module
            (import "cluaiz" "http_fetch" (func $fetch (param i32 i32) (result i64)))
            (memory (export "memory") 1)
            (global $next (mut i32) (i32.const 1024))
            (func (export "allocate") (param $n i32) (result i32) (local $at i32)
                global.get $next local.set $at
                global.get $next local.get $n i32.add global.set $next
                local.get $at)
            (func (export "execute_cel") (param $p i32) (param $l i32) (result i64)
                local.get $p local.get $l call $fetch))"#;
        let answer = run(&wasm(caller), br#"{"url":"https://example.com/"}"#, None).unwrap();
        assert!(String::from_utf8_lossy(&answer).contains("no_permission"));
    }

    #[test]
    fn the_time_needs_no_permission() {
        let answer = run_with(&wasm(ECHO), b"{}", None, NetAccess::none()).unwrap();
        assert_eq!(answer, b"{}", "a plugin that reads the clock runs without any permission");
    }

    #[test]
    fn a_loop_that_never_ends_is_stopped() {
        let forever = r#"(module (memory (export "memory") 1)
            (func (export "allocate") (param i32) (result i32) i32.const 0)
            (func (export "execute_cel") (param i32 i32) (result i64) (loop $l (br $l)) i64.const 0))"#;
        assert!(run(&wasm(forever), b"x", None).is_err());
    }

    #[test]
    fn a_plugin_cannot_take_more_memory_than_allowed() {
        // 100 pages (6.4 MB) at the start, with 1 MB allowed
        let big = r#"(module (memory (export "memory") 100)
            (func (export "allocate") (param i32) (result i32) i32.const 0)
            (func (export "execute_cel") (param i32 i32) (result i64) i64.const 0))"#;
        assert!(run(&wasm(big), b"x", Some(1)).is_err());
    }

    #[test]
    fn a_module_runs_its_named_function_within_its_budget() {
        let named = ECHO.replace("execute_cel", "main");
        let budget = super::Budget { function: "main".into(), memory_bytes: 1 << 20, fuel: 1_000_000 };
        assert_eq!(super::run_module(&wasm(&named), b"[1]", &budget, NetAccess::none()).unwrap(), b"[1]");
        let forever = r#"(module (memory (export "memory") 1)
            (func (export "allocate") (param i32) (result i32) i32.const 0)
            (func (export "main") (param i32 i32) (result i64) (loop $l (br $l)) i64.const 0))"#;
        assert!(matches!(super::run_module(&wasm(forever), b"x", &budget, NetAccess::none()), Err(super::ModuleError::Limit(_))));
        let missing = super::Budget { function: "absent".into(), ..budget };
        assert!(matches!(super::run_module(&wasm(&named), b"x", &missing, NetAccess::none()), Err(super::ModuleError::Failed(_))));
    }

    #[test]
    fn an_answer_outside_its_memory_is_an_error() {
        let bad = r#"(module (memory (export "memory") 1)
            (func (export "allocate") (param i32) (result i32) i32.const 0)
            (func (export "execute_cel") (param i32 i32) (result i64) i64.const -1))"#;
        assert!(run(&wasm(bad), b"x", None).is_err());
    }
}
