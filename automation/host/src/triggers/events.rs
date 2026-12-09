//! `engine` triggers: Engine events (docs/automation/events.md#engine-events) start the automations
//! waiting for them. An automation's own runs do not start it again through `automation.finished` or
//! `automation.failed`.

use crate::service::Service;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

fn source_scope(service: &Service, source: &serde_json::Value) -> Option<String> {
    if let Some(id) = source.get("run_id").and_then(serde_json::Value::as_str) {
        match cluaiz_automation::journal::find_run(&service.paths, id) {
            Ok(Some(run)) => return Some(run.key().project),
            Ok(None) => {},
            Err(error) => { tracing::error!("Automation event source unavailable: {error}"); return None; }
        }
    }
    Some(crate::service::project_scope(source.get("project").and_then(serde_json::Value::as_str).unwrap_or_default()))
}

/// Subscribes at once (so `engine.started` is not missed), then loads the automations and passes each
/// event to the automations that wait for it
pub fn listen(service: Arc<Service>) {
    let mut events = cluaiz_cep::events::subscribe();
    tokio::spawn(async move {
        super::sync_all(&service, true).await;
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!("Automation missed {missed} Engine events (too many at once)");
                    continue;
                }
                Err(RecvError::Closed) => return,
            };
            if event.name == crate::reach::EMITTED {
                let name = event.data["name"].as_str().unwrap_or_default();
                let from = &event.data["from"];
                let Some(from_project) = source_scope(&service, from) else { continue };
                for (project, automation, id) in service.triggers.listening_for_emit(name, &from_project, from["automation"].as_str().unwrap_or_default()) {
                    let data = json!({ "name": name, "data": event.data["data"], "from": from, "hops": event.data["hops"], "at": event.at });
                    let service = service.clone();
                    tokio::spawn(async move { super::fire(&service, &project, &automation, &id, data).await });
                }
                continue;
            }
            let Some(source) = source_scope(&service, &event.data) else { continue };
            for (project, name, id) in service.triggers.listening_for(&event.name) {
                let own = event.data.get("automation").and_then(|f| f.as_str()) == Some(name.as_str()) && source == project;
                if own {
                    continue;
                }
                let data = json!({ "event": event.name, "data": event.data, "at": event.at });
                let service = service.clone();
                tokio::spawn(async move { super::fire(&service, &project, &name, &id, data).await });
            }
        }
    });
}
