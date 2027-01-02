//! One entry for every transport: bytes in, bytes out. HTTP, the native
//! pipe, the C ABI and the MCP facade all call `Engine::call` or `Engine::invoke`.

use crate::approval::ApprovalStore;
use crate::discover::Discovery;
use crate::envelope::{self, Incoming, Item, Meta as CallMeta};
use crate::error::{self, CepError};
use crate::principal::{Principal, Scope};
use crate::registry::{digest_of, Call, Registry, Shared};
use crate::task::TaskStore;
use serde_json::{Map, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_batch: usize,
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { max_batch: 32, max_depth: 64 }
    }
}

/// One line of the audit log: written for write, exec and admin calls and for every denial
#[derive(Debug, Clone)]
pub struct AuditEntry<'a> {
    pub principal: &'a str,
    pub method: &'a str,
    pub scope: Option<Scope>,
    pub digest: [u8; 32],
    /// The error code, or `None` for success
    pub code: Option<i32>,
    pub ms: u64,
}

pub trait Audit: Send + Sync {
    fn record(&self, entry: &AuditEntry);
}

pub struct Engine<Ctx> {
    registry: Registry<Ctx>,
    shared: Arc<Shared>,
    limits: Limits,
    audit: Option<Arc<dyn Audit>>,
}

impl<Ctx: Clone + Send + 'static> Engine<Ctx> {
    pub fn new(registry: Registry<Ctx>, approvals: ApprovalStore, tasks: TaskStore, limits: Limits, title: &str, version: &str) -> Self {
        let shared = Arc::new(Shared { approvals, tasks: Arc::new(tasks), discovery: OnceLock::new(), closed: OnceLock::new() });
        let _ = shared.discovery.set(Discovery::build(&registry, title, version));
        Self { registry, shared, limits, audit: None }
    }

    pub fn with_audit(mut self, audit: Arc<dyn Audit>) -> Self {
        self.audit = Some(audit);
        self
    }

    /// The files and folders that are the owner's alone or nobody's, as they are for the caller of a call
    pub fn with_closed(self, paths: fn(&Principal) -> crate::closed::Closed) -> Self {
        let _ = self.shared.closed.set(paths);
        self
    }

    pub fn registry(&self) -> &Registry<Ctx> {
        &self.registry
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// A body in, the response body out; `None` when there is nothing to answer (notifications)
    pub async fn call(&self, ctx: Ctx, principal: Arc<Principal>, body: &[u8]) -> Option<Vec<u8>> {
        let reply = match envelope::parse(body, self.limits.max_batch, self.limits.max_depth) {
            Err(error) => Some(envelope::err(Value::Null, &error)),
            Ok(Incoming::Single(item)) => self.item(ctx, &principal, item).await,
            Ok(Incoming::Batch(items)) => {
                // In order, one after another: predictable for scripts and small models
                let mut replies = Vec::new();
                for item in items {
                    if let Some(reply) = self.item(ctx.clone(), &principal, item).await {
                        replies.push(reply);
                    }
                }
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
        };
        reply.map(|reply| serde_json::to_vec(&reply).unwrap_or_default())
    }

    async fn item(&self, ctx: Ctx, principal: &Arc<Principal>, item: Item) -> Option<Value> {
        match item {
            Err((id, error)) => Some(envelope::err(id, &error)),
            Ok(request) => {
                let outcome = self.invoke(ctx, principal.clone(), &request.method, request.params, request.meta).await;
                let id = request.id?;
                Some(match outcome {
                    Ok(result) => envelope::ok(id, result),
                    Err(error) => envelope::err(id, &error),
                })
            }
        }
    }

    /// One call by name: lookup, scope check, params check, the method, audit
    pub async fn invoke(&self, ctx: Ctx, principal: Arc<Principal>, method: &str, params: Map<String, Value>, meta: CallMeta) -> Result<Value, CepError> {
        let started = Instant::now();
        let digest = digest_of(&params);
        let Some(entry) = self.registry.get(method) else {
            let (close, group) = self.registry.suggestions(method);
            return Err(CepError::method_not_found(method, close, group));
        };
        if let Err(denied) = principal.allow(entry.meta.scope, entry.meta.owner_only) {
            self.record(&principal, entry.name, Some(entry.meta.scope), digest, Some(denied.code), started);
            return Err(denied);
        }
        if !principal.allows_method(entry.name) {
            let denied = CepError::forbidden(&format!("group {}", entry.name.split('.').next().unwrap_or(entry.name)));
            self.record(&principal, entry.name, Some(entry.meta.scope), digest, Some(denied.code), started);
            return Err(denied);
        }
        let stop_with_caller = meta.stop_with_caller;
        let mut call = Call::new(principal.clone(), entry.name, digest, meta.approval, self.shared.clone());
        call.asks_itself = meta.asks_itself;
        let audited = call.audited.clone();
        let future = (entry.handler)(ctx, call, Value::Object(params));
        // A panic in a method becomes an internal error, never a dropped connection. The method runs
        // to its end even when the caller stops waiting, unless the caller asked otherwise
        // (`stop_with_caller`, an automation step's timeout or cancel)
        let mut task = AbortOnDrop(tokio::spawn(future), stop_with_caller);
        let outcome = match (&mut task.0).await {
            Ok(outcome) => outcome,
            Err(join) => {
                let trace = uuid::Uuid::new_v4().simple().to_string();
                tracing::error!("CEP method {method} failed (trace {trace}): {join}");
                Err(CepError::internal(&trace))
            }
        };
        let code = outcome.as_ref().err().map(|e| e.code);
        let denied = matches!(code, Some(error::UNAUTHENTICATED | error::FORBIDDEN | error::APPROVAL_REQUIRED));
        let accepted_packet = code.is_none() && !entry.meta.audit_accepted && !audited.load(Ordering::Acquire);
        if (entry.meta.scope != Scope::Read || denied) && !accepted_packet {
            self.record(&principal, entry.name, Some(entry.meta.scope), digest, code, started);
        }
        outcome
    }

    fn record(&self, principal: &Principal, method: &str, scope: Option<Scope>, digest: [u8; 32], code: Option<i32>, started: Instant) {
        if let Some(audit) = &self.audit {
            let ms = started.elapsed().as_millis() as u64;
            audit.record(&AuditEntry { principal: &principal.id, method, scope, digest, code, ms });
        }
    }
}

/// A method's task; with `true` it is ended when the call awaiting it is dropped (ending a finished
/// task does nothing)
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>, bool);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        if self.1 {
            self.0.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{Meta, NoParams};
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    /// Whether the method of each test ended early (its future was dropped before the sleep ended)
    static STOPPED: AtomicBool = AtomicBool::new(false);
    static KEPT_STOPPED: AtomicBool = AtomicBool::new(false);

    struct Flag(&'static AtomicBool);
    impl Drop for Flag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn waiting(flag: &'static AtomicBool) -> Engine<()> {
        let mut registry: Registry<()> = Registry::new();
        registry.add("test.wait", Meta::new(Scope::Read, "Waits").example(json!({}), json!(1)), move |_: (), _: Call, _: NoParams| async move {
            let _flag = Flag(flag);
            tokio::time::sleep(Duration::from_millis(400)).await;
            std::mem::forget(_flag);
            Ok(1)
        });
        Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(4, 60_000, 60_000), Limits::default(), "test", "0")
    }

    #[tokio::test]
    async fn a_call_that_asks_to_stop_with_its_caller_stops_its_method() {
        let engine = waiting(&STOPPED);
        let call = engine.invoke((), Arc::new(Principal::owner()), "test.wait", Map::new(), CallMeta { stop_with_caller: true, ..Default::default() });
        assert!(tokio::time::timeout(Duration::from_millis(50), call).await.is_err());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(STOPPED.load(Ordering::SeqCst), "the method kept running after its caller stopped waiting");
    }

    #[tokio::test]
    async fn a_client_call_runs_to_its_end_when_the_caller_goes() {
        let engine = waiting(&KEPT_STOPPED);
        let call = engine.invoke((), Arc::new(Principal::owner()), "test.wait", Map::new(), CallMeta::default());
        assert!(tokio::time::timeout(Duration::from_millis(50), call).await.is_err());
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(!KEPT_STOPPED.load(Ordering::SeqCst), "a client's method was cut off halfway");
    }

    #[derive(Default)]
    struct Lines(std::sync::Mutex<Vec<(String, Option<i32>)>>);
    impl Audit for Lines {
        fn record(&self, entry: &AuditEntry) {
            self.0.lock().unwrap().push((entry.method.to_owned(), entry.code));
        }
    }

    #[derive(serde::Deserialize, schemars::JsonSchema)]
    struct Packet {
        good: bool,
        #[serde(default)]
        last: bool,
    }

    #[tokio::test]
    async fn a_packet_that_starts_work_is_audited_when_its_method_says_so() {
        let mut registry = Registry::new();
        let meta = Meta::new(Scope::Exec, "Packet").example(json!({ "good": true }), json!(true)).stream_packet();
        registry.add("test.packet", meta, |_: (), call: Call, p: Packet| async move {
            if p.last {
                call.audit();
            }
            Ok(true)
        });
        let lines = Arc::new(Lines::default());
        let engine = Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(1, 1000, 1000), Limits::default(), "t", "0").with_audit(lines.clone());
        for last in [false, false, true, false] {
            let params = json!({ "good": true, "last": last }).as_object().unwrap().clone();
            engine.invoke((), Arc::new(Principal::owner()), "test.packet", params, CallMeta::default()).await.unwrap();
        }
        assert_eq!(*lines.0.lock().unwrap(), [("test.packet".to_owned(), None)]);
    }

    #[tokio::test]
    async fn accepted_stream_packets_are_not_audited_and_everything_else_is() {
        let mut registry = Registry::new();
        for (name, packet) in [("test.packet", true), ("test.start", false)] {
            let meta = Meta::new(Scope::Exec, "Packet").example(json!({ "good": true }), json!(true));
            let meta = if packet { meta.stream_packet() } else { meta };
            registry.add(name, meta, |_: (), _, p: Packet| async move {
                if p.good { Ok(true) } else { Err(CepError::conflict("late", "Late")) }
            });
        }
        let lines = Arc::new(Lines::default());
        let engine = Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(1, 1000, 1000), Limits::default(), "t", "0").with_audit(lines.clone());
        let mut reader = Principal::owner();
        reader.scopes = vec![Scope::Read];
        for who in [Arc::new(Principal::owner()), Arc::new(reader)] {
            for name in ["test.start", "test.packet"] {
                for good in [true, false] {
                    let params = json!({ "good": good }).as_object().unwrap().clone();
                    let _ = engine.invoke((), who.clone(), name, params, CallMeta::default()).await;
                }
            }
        }
        let late = Some(error::CONFLICT);
        let denied = Some(error::FORBIDDEN);
        let expected = [("test.start", None), ("test.start", late), ("test.packet", late), ("test.start", denied), ("test.start", denied), ("test.packet", denied), ("test.packet", denied)];
        let seen = lines.0.lock().unwrap().clone();
        assert_eq!(seen, expected.map(|(name, code)| (name.to_owned(), code)));
    }
}
