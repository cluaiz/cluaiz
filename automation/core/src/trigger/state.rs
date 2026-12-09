//! What triggers keep between events, per automation, next to its other state
//! (`<automations>/state/<project>/<automation>/`): `triggers.json` holds each trigger's last planned time,
//! counters, last error and poll answers; `dedupe.json` the `dedupe` values seen.

use super::{time_text, Owner};
use crate::run::state::{kept, keep, WRITING};
use std::io;
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};

/// What a trigger counts (`automations.get` shows them)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Count {
    /// A run was created
    Runs,
    /// `filter` was false
    Filtered,
    /// A `dedupe` repeat
    Duplicate,
    /// Dropped by `concurrency: skip` or a full queue
    Skipped,
    /// A webhook without the right secret, or over its limits
    Refused,
    /// A poll that failed, a filter that could not be worked out, a run that could not be created
    Errors,
}

impl Count {
    pub fn as_str(self) -> &'static str {
        match self {
            Count::Runs => "runs",
            Count::Filtered => "filtered",
            Count::Duplicate => "duplicate",
            Count::Skipped => "skipped",
            Count::Refused => "refused",
            Count::Errors => "errors",
        }
    }
}

/// Every trigger's kept state of an automation, by trigger id
pub fn read(owner: &Owner) -> io::Result<Map<String, Value>> {
    let _guard = crate::store::lock();
    kept(owner.paths, owner.project, owner.name(), "triggers.json")
}

pub fn of(owner: &Owner, id: &str) -> io::Result<Value> {
    Ok(read(owner)?.remove(id).unwrap_or_else(|| json!({})))
}

/// Changes one trigger's state; triggers of the same automation write one at a time
pub fn update(owner: &Owner, id: &str, change: impl FnOnce(&mut Map<String, Value>)) -> io::Result<()> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = kept(owner.paths, owner.project, owner.name(), "triggers.json")?;
    let entry = all.entry(id.to_string()).or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    if let Some(map) = entry.as_object_mut() {
        change(map);
    }
    keep(owner.paths, owner.project, owner.name(), "triggers.json", &all)
}

pub fn count(owner: &Owner, id: &str, what: Count) -> io::Result<()> {
    update(owner, id, |state| {
        let counts = state.entry("counts").or_insert_with(|| json!({}));
        let n = counts.get(what.as_str()).and_then(Value::as_u64).unwrap_or(0);
        counts[what.as_str()] = json!(n + 1);
        if what == Count::Runs {
            state.insert("last_event_at".into(), json!(time_text(Utc::now())));
        }
    })
}

/// A trigger that could not do its work (a poll failed): shown by `automations.get` until it works again
pub fn failed(owner: &Owner, id: &str, message: &str) -> io::Result<()> {
    update(owner, id, |state| {
        let counts = state.entry("counts").or_insert_with(|| json!({}));
        let n = counts.get("errors").and_then(Value::as_u64).unwrap_or(0);
        counts["errors"] = json!(n + 1);
        state.insert("last_error".into(), json!({ "message": message, "at": time_text(Utc::now()) }));
    })
}

pub fn worked(owner: &Owner, id: &str) -> io::Result<()> {
    update(owner, id, |state| { state.remove("last_error"); })
}

/// The last planned time a time trigger started a run (or began counting from)
pub fn last_planned(owner: &Owner, id: &str) -> io::Result<Option<DateTime<Utc>>> {
    let state = of(owner, id)?;
    Ok(state.get("last_planned").and_then(Value::as_str).and_then(|text| DateTime::parse_from_rfc3339(text).ok()).map(|t| t.with_timezone(&Utc)))
}

pub fn set_last_planned(owner: &Owner, id: &str, time: DateTime<Utc>) -> io::Result<()> {
    update(owner, id, |state| {
        state.insert("last_planned".into(), json!(time_text(time)));
    })
}

/// True the first time `key` is seen for this trigger within `keep_ms`; it is then remembered
pub fn first_time(owner: &Owner, id: &str, key: &str, keep_ms: i64, now: DateTime<Utc>) -> io::Result<bool> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut seen = kept(owner.paths, owner.project, owner.name(), "dedupe.json")?;
    let now_ms = now.timestamp_millis();
    seen.retain(|_, until| until.as_i64().is_some_and(|until| until > now_ms));
    let name = format!("{id}\u{1f}{key}");
    if seen.contains_key(&name) {
        return Ok(false);
    }
    seen.insert(name, json!(now_ms + keep_ms));
    keep(owner.paths, owner.project, owner.name(), "dedupe.json", &seen)?;
    Ok(true)
}
