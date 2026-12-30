//! Runs Cluaiz Automation next to the Engine. The Engine does not depend on this crate: the
//! `cluaiz` program installs it before the server starts ([`install`]), and from then on it
//! serves the `automations.*` methods and reaches the Engine only through its public doors.

mod attachments;
mod catalog;
mod chats;
mod engine;
mod folders;
mod ingest;
mod methods;
mod reach;
mod cross_project;
mod http;
mod approval;
mod database;
mod records;
mod record_copy;
mod routes;
mod runs;
mod service;
#[cfg(test)]
mod test_job_functions;
#[cfg(test)]
mod test_new_paths;
#[cfg(test)]
mod test_project_org;
#[cfg(test)]
mod test_saved_things;
mod tools;
mod triggers;
mod webhook;

use cluaiz_api::cep::extensions::{Caller, Extension, ToolCall, ToolList};
use cluaiz_api::cep::CallCtx;
use cluaiz_api::AppState;
use cluaiz_cep::Registry;
use serde_json::{Map, Value};
use std::sync::Arc;

struct Automation;

impl Extension for Automation {
    fn register(&self, registry: &mut Registry<CallCtx>) {
        methods::register(registry);
    }

    fn start(&self, state: Arc<AppState>) {
        let service = service::get(&state);
        service.resume_all();
        triggers::listen(service);
    }

    fn routes(&self) -> Option<axum::Router<Arc<AppState>>> {
        Some(webhook::routes())
    }

    fn restore_storage_rows(
        &self, kind: &str, projects: &[cluaiz_agents::workspace::record_copy::CopyProject],
        rows: &[cluaiz_agents::memory::backends::copy_records::Row],
    ) -> anyhow::Result<bool> { record_copy::restore(kind, projects, rows) }

    fn native_storage_rows(
        &self, kind: &str, projects: &[cluaiz_agents::workspace::record_copy::CopyProject],
    ) -> anyhow::Result<Option<Vec<cluaiz_agents::memory::backends::copy_records::Row>>> {
        record_copy::rows(kind, projects)
    }

    fn tools(&self, state: Arc<AppState>, user: Option<String>) -> Option<ToolList> {
        Some(Box::pin(tools::list(state, user)))
    }

    fn call_tool(&self, state: Arc<AppState>, name: &str, arguments: Map<String, Value>, caller: Caller) -> Option<ToolCall> {
        name.starts_with(tools::PREFIX).then(|| Box::pin(tools::call(state, name.to_string(), arguments, caller)) as ToolCall)
    }
}

/// Installs Automation and the extensions of the host program: extensions can be installed only once in a
/// process. Call once, before the server boots; a second call does nothing and gives `false`.
pub fn install_with(extra: Vec<Arc<dyn Extension>>) -> bool {
    let mut extensions: Vec<Arc<dyn Extension>> = vec![Arc::new(Automation)];
    extensions.extend(extra);
    let installed = cluaiz_api::cep::extensions::install(extensions);
    if !installed {
        tracing::warn!("Extensions were already installed");
    }
    installed
}
