//! Every CEP method of the Engine, one module per group. The protocol's own methods
//! (`rpc.discover`, `tasks.*`) come from the `cluaiz-cep` crate.

use super::CallCtx;
use cluaiz_cep::Registry;

pub mod activity;
pub mod agents;
pub mod approvals;
pub mod artifacts;
pub mod audio;
pub mod audit;
pub mod chat;
pub mod config;
pub mod context;
pub mod embeddings;
pub mod fs;
mod fs_picker;
pub mod invites;
pub mod kv;
pub mod lock;
pub mod memory;
pub mod sessions;
pub mod models;
pub mod notes;
pub mod orgs;
pub mod org_teams;
pub mod profile;
pub mod prompts;
pub mod projects;
pub mod providers;
pub mod storage;
pub mod storage_rules;
pub mod system;
pub mod system_exec;
pub mod security;
pub mod tokens;
pub mod tools;
pub mod web;
pub mod workspace;
pub mod voice;

pub fn registry() -> Registry<CallCtx> {
    let mut registry = Registry::new();
    activity::register(&mut registry);
    agents::register(&mut registry);
    approvals::register(&mut registry);
    artifacts::register(&mut registry);
    audio::register(&mut registry);
    voice::register(&mut registry);
    audit::register(&mut registry);
    chat::register(&mut registry);
    config::register(&mut registry);
    context::register(&mut registry);
    embeddings::register(&mut registry);
    fs::register(&mut registry);
    invites::register(&mut registry);
    kv::register(&mut registry);
    lock::register(&mut registry);
    memory::register(&mut registry);
    sessions::register(&mut registry);
    models::register(&mut registry);
    notes::register(&mut registry);
    orgs::register(&mut registry);
    org_teams::register(&mut registry);
    profile::register(&mut registry);
    projects::register(&mut registry);
    prompts::register(&mut registry);
    providers::register(&mut registry);
    storage::register(&mut registry);
    storage_rules::register(&mut registry);
    system::register(&mut registry);
    system_exec::register(&mut registry);
    security::register(&mut registry);
    tokens::register(&mut registry);
    tools::register(&mut registry);
    web::register(&mut registry);
    workspace::register(&mut registry);
    registry
}
