//! Connections belong to an authorised project and are used by an admin of its organisation.
use super::{Approved, super::net};
use crate::memory::directory::{self, LOCAL_USER};
use anyhow::{ensure, Result};
use std::path::Path;
use url::Url;
use base64::{Engine, engine::general_purpose::STANDARD};
#[path="query_key.rs"]
pub(in crate::plugins) mod query_key;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    origin: String,
    kind: String,
    methods: Vec<String>,
    secret: String,
    #[serde(default)]
    parameter: Option<String>,
}

fn key(raw: &str) -> Result<Key> {
    let k: Key = serde_json::from_str(raw).map_err(|_| anyhow::anyhow!("Invalid connection JSON"))?;
    let u = Url::parse(&k.origin).map_err(|_| anyhow::anyhow!("Invalid connection origin"))?;
    ensure!(u.scheme()=="https" && u.origin().ascii_serialization()==k.origin, "Use a canonical HTTPS origin");
    ensure!(matches!(k.kind.as_str(),"bearer"|"api_key"|"basic"|"api_key_query"),
        "Use bearer, api_key, basic or api_key_query");
    ensure!(match (&k.parameter, k.kind.as_str()) {
        (Some(name), "api_key_query") => (1..=64).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-'|b'.')),
        (None, kind) => kind != "api_key_query",
        _ => false,
    }, "Only api_key_query requires a parameter name");
    ensure!(!k.methods.is_empty() && k.methods.iter().all(|s| matches!(s.as_str(),
        "GET"|"HEAD"|"OPTIONS"|"POST"|"PUT"|"PATCH"|"DELETE")), "Invalid allowed methods");
    ensure!((8..=2048).contains(&k.secret.len()) && k.secret.bytes().all(|b| b.is_ascii_graphic()
        && !matches!(b, b'{' | b'}' | b'"' | b'\\')), "Invalid connection secret");
    if k.kind=="basic" {
        ensure!(k.secret.split_once(':').is_some_and(|(user,pass)| !user.is_empty() && pass.len()>=8),
            "Basic requires a username and password");
    }
    Ok(k)
}

fn valid(s: &str) -> bool {
    (1..=100).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'))
}

pub(crate) fn valid_reference(s: &str) -> bool {
    let mut p = s.split(':');
    p.next()==Some("connection") && p.next().is_some_and(valid) && p.next().is_some_and(valid) && p.next().is_none()
}

pub struct Scope {
    pub(super) id: String,
    pub(super) work: std::path::PathBuf,
    section: String,
}

impl Scope {
    pub fn owner(work: &Path, owner: bool) -> Result<Self> {
        ensure!(owner, "Only the local owner can use a connection");
        directory::ensure_user(LOCAL_USER)?;
        let dir = work.canonicalize()?;
        let mut projects = crate::workspace::projects::Projects::shared().list()?.into_iter()
            .filter(|p| p.work_dir.canonicalize().is_ok_and(|d| d == dir));
        let project = projects.next().ok_or_else(|| anyhow::anyhow!("Select a registered project"))?.project;
        let (id, org) = (project.id.clone(), project.org());
        ensure!(valid(&id) && projects.next().is_none(), "Ambiguous connection project");
        let organisation = directory::org(&org)?.ok_or_else(|| anyhow::anyhow!("Unknown organisation"))?;
        ensure!(directory::manages(&org, LOCAL_USER)? && organisation.deleting_after.is_none(), "Organisation owner or admin required");
        Ok(Self { work:dir, section: format!("$http:{id}"), id })
    }

    /// Trusted dispatchers refresh this after approval and again before queued execution.
    pub fn refreshed(&self) -> Result<Self> {
        let current = Self::owner(&self.work, true)?;
        ensure!(current.id == self.id && current.section == self.section, "Connection scope changed");
        Ok(current)
    }

    pub fn project_id(&self) -> &str { &self.id }
    pub fn work_dir(&self) -> &Path { &self.work }

    pub fn chat(user: Option<&str>, session: &str) -> Result<Self> {
        ensure!(user == Some(LOCAL_USER), "Local owner required");
        let current = crate::ToolsEngine::current_project().ok_or_else(|| anyhow::anyhow!("No active project"))?;
        let scope = Self::owner(&current.work,true)?;
        let h = crate::memory::store_for(session).header(session)?.ok_or_else(|| anyhow::anyhow!("No session"))?;
        ensure!(scope.id==current.id && h.project_id.as_ref()==Some(&scope.id)
            && directory::owner_of(&h)==LOCAL_USER && directory::org_of(&h)==crate::workspace::project_org(&scope.id).map_err(anyhow::Error::msg)?,
            "Connection session mismatch");
        Ok(scope)
    }

    fn alias<'a>(&self, name: &'a str) -> Result<&'a str> {
        let alias = name.strip_prefix(&format!("connection:{}:",self.id)).filter(|v| valid(v));
        alias.ok_or_else(|| anyhow::anyhow!("Expected connection:<active project id>:<name>"))
    }

    pub fn save(&self, dir: &Path, name: &str, raw: &str) -> Result<()> {
        let alias = self.alias(name)?;
        if !raw.is_empty() { key(raw)?; }
        net::save_setting(&self.section,alias,raw,dir)?;
        Ok(())
    }

    pub fn list(&self, dir: &Path) -> Vec<net::UserSetting> {
        let mut names: Vec<_> = net::read_settings(&self.section,dir).into_keys().filter(|s| valid(s)).collect();
        names.sort();
        names.into_iter().map(|s| net::UserSetting {
            name: format!("connection:{}:{s}",self.id), info: "Project HTTPS connection".into(),
            required:false, secret:true, set:true, in_system:false
        }).collect()
    }

    pub(super) fn apply(&self, dir: &Path, name: &str, request: &mut Approved) -> Result<()> {
        let alias = self.alias(name)?;
        let raw = net::read_settings(&self.section,dir).remove(alias).ok_or_else(|| anyhow::anyhow!("Unknown connection"))?;
        let k = key(&raw)?;
        ensure!(k.origin == request.url.origin().ascii_serialization() && k.methods.contains(&request.method),
            "Connection does not allow this origin or method");
        if let Some(parameter) = k.parameter {
            return query_key::apply(request,parameter,&k.secret);
        }
        let (header,value) = if k.kind=="bearer" { ("authorization",format!("Bearer {}",k.secret)) }
            else if k.kind=="basic" { ("authorization",format!("Basic {}",STANDARD.encode(k.secret))) }
            else { ("x-api-key",k.secret) };
        request.headers.insert(header.into(),value);
        Ok(())
    }
}

/// Removes every connection of a project
pub(crate) fn remove_all(project: &str) -> Result<()> {
    let (section, dir) = (format!("$http:{project}"), cluaiz_core::EnvironmentManager::current().config_dir());
    for name in net::read_settings(&section, &dir).into_keys() {
        net::save_setting(&section, &name, "", &dir)?;
    }
    Ok(())
}

pub(in crate::plugins) fn private_values(headers: &std::collections::HashMap<String,String>) -> Vec<String> {
    let Some(value)=headers.get("authorization") else {
        return headers.get("x-api-key").cloned().into_iter().collect();
    };
    if let Some(raw)=value.strip_prefix("Basic ") {
        let mut values=vec![raw.to_owned()];
        if let Some(decoded)=STANDARD.decode(raw).ok().and_then(|b|String::from_utf8(b).ok()) {
            if let Some((_,pass))=decoded.split_once(':') {values.push(pass.to_owned());}
        }
        return values;
    }
    value.strip_prefix("Bearer ").map(String::from).into_iter().collect()
}

pub(in crate::plugins) fn filter(reply: serde_json::Value, secret: Option<&str>) -> serde_json::Value {
    let contains = |text: &str, s: &str| text.contains(s)
        || url::form_urlencoded::parse(text.as_bytes()).any(|(key,value)| key.contains(s) || value.contains(s));
    let reflects = |s: &str| {
        reply["truncated"]==true || reply.as_object().is_some_and(|obj|
            obj.values().any(|v| v.as_str().is_some_and(|text| contains(text,s)))) ||
        reply["body"].as_str().and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok())
            .is_some_and(|json| contains(&json.to_string(),s))
    };
    if secret.is_some_and(reflects) {
        return serde_json::json!({"code":"private_response","error":"Private or incomplete response withheld"});
    }
    reply
}

#[cfg(test)]
#[path="test_connection.rs"]
mod tests;

#[cfg(test)]
#[path="test_connection_org.rs"]
mod organisation_tests;
