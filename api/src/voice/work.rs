//! Per-call receipts for authorized read-only background jobs.
//! The caller must reauthorize the session before every operation.
use super::session::{Session, State, Turn};
use cluaiz_cep::{task::TaskScope, CepError, TaskHandle, TaskStore};
use serde_json::Value;
use std::{collections::HashMap, future::Future, sync::Arc};

struct Receipt {
    digest: [u8; 32],
    id: String,
    delivered: bool,
}
pub struct Work {
    identity: Arc<()>,
    store: Arc<TaskStore>,
    receipts: HashMap<String, Receipt>,
}
impl Work {
    pub fn new(s: &Session, store: Arc<TaskStore>) -> Self {
        Self {
            identity: s.identity.clone(),
            store,
            receipts: HashMap::new(),
        }
    }
    fn scope(&self, s: &Session) -> Result<TaskScope, CepError> {
        if !Arc::ptr_eq(&self.identity, &s.identity)
            || matches!(s.state(), State::Failed | State::Ended)
        {
            return Err(CepError::not_found("call_not_found", "No active call"));
        }
        let o = s.owner();
        Ok(TaskScope {
            organization: o.organization.clone(),
            project: o.project.clone(),
            chat: o.chat.clone(),
        })
    }
    /// Idempotent within this live call. Never submit side effects through this interface.
    pub fn submit<F, Fut>(
        &mut self,
        s: &Session,
        t: &Turn,
        key: &str,
        digest: [u8; 32],
        run: F,
    ) -> Result<String, CepError>
    where
        F: FnOnce(TaskHandle) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Value, CepError>> + Send + 'static,
    {
        let scope = self.scope(s)?;
        if !s.accepts(t) || key.trim().is_empty() || key.len() > 128 {
            return Err(CepError::invalid_params(
                "Invalid turn or request ID",
                Vec::new(),
                None,
            ));
        }
        if let Some(old) = self.receipts.get(key) {
            return if old.digest == digest {
                Ok(old.id.clone())
            } else {
                Err(CepError::conflict(
                    "request_conflict",
                    "Request ID already used",
                ))
            };
        }
        if self.receipts.len() >= 128 {
            return Err(CepError::conflict(
                "work_limit",
                "Call receipt limit reached",
            ));
        }
        let view = self.store.start_scoped(
            &s.owner().principal,
            "work.start",
            Some(scope),
            None,
            move |h| async move {
                if h.is_cancelled() {
                    return Err(CepError::cancelled());
                }
                run(h).await
            },
        )?;
        let id = view["task_id"]
            .as_str()
            .ok_or_else(|| CepError::internal("work.start"))?
            .to_owned();
        self.receipts.insert(
            key.into(),
            Receipt {
                digest,
                id: id.clone(),
                delivered: false,
            },
        );
        Ok(id)
    }
    fn known(&self, s: &Session, id: &str) -> Result<TaskScope, CepError> {
        if !self.receipts.values().any(|r| r.id == id) {
            return Err(CepError::not_found("task_not_found", "Unknown task"));
        }
        self.scope(s)
    }
    pub fn status(&self, s: &Session, id: &str) -> Result<Value, CepError> {
        self.store
            .scoped_status(&s.owner().principal, id, &self.known(s, id)?)
    }
    pub fn cancel(&self, s: &Session, id: &str) -> Result<Value, CepError> {
        self.store
            .scoped_cancel(&s.owner().principal, id, &self.known(s, id)?)
    }
    /// Take a terminal result once, only after the detector reports an idle boundary.
    pub async fn take_idle(
        &mut self,
        s: &Session,
        id: &str,
        quiet: bool,
    ) -> Result<Option<Value>, CepError> {
        let scope = self.known(s, id)?;
        if !quiet || s.state() != State::Listening {
            return Ok(None);
        }
        let mut view = self.status(s, id)?;
        let receipt = self
            .receipts
            .values_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| CepError::internal("work.status"))?;
        if receipt.delivered {
            return Ok(None);
        }
        match view["status"].as_str() {
            Some("completed") => {
                view["result"] = self
                    .store
                    .scoped_result(&s.owner().principal, id, Some(&scope), 0)
                    .await?
            }
            Some("cancelled") if view["stop_confirmed"] != true => return Ok(None),
            Some("failed" | "cancelled") => {}
            _ => return Ok(None),
        }
        receipt.delivered = true;
        Ok(Some(view))
    }
}
