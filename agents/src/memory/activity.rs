//! Activity: one line per action, kept by day, with month and all-time totals.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/activity/
//!   overview.json                 all-time totals
//!   <yyyy-mm>/month.json          the month's totals
//!   <yyyy-mm>/<yyyy-mm-dd>.jsonl  one line per action of that day (UTC)
//! <CLUAIZ_HOME>/memory/orgs/<org id>/activity/     the same three, of what was done in the organisation
//! ```
//! Every reading takes all of them together. Lines of an organisation from before 0.5.0 stay in the first folder.
//!
//! A line carries numbers and a pointer (session, seq), never the text of a message:
//! `{ id, ts, kind, session, org, user, agent, model, automation, project, where, input_tokens,
//! output_tokens, ms, tool, status, path, added, removed, command, made_by }`. `user` and `org` are the
//! chat's, and what the totals count; `made_by` names who asked when that is somebody else. Kinds: `model_call`, `tool_call`, `file_change`,
//! `command` (git commit / git push), `agent_run`, `automation_run`, `session_created`,
//! `session_deleted`. The totals are updated with each line and can be made again from the day
//! files (`rebuild`). Names follow OpenTelemetry GenAI where it has one (model, input and output
//! tokens), so an export is a mapping.

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Mutex;

static WRITE: Mutex<()> = Mutex::new(());

thread_local! {
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn root() -> PathBuf {
    TEST_ROOT.with(|r| r.borrow().clone()).unwrap_or_else(|| super::memory_root().join("activity"))
}

/// The folder of the lines of `org`: its own beside `org.json` while the organisation is there
fn root_of(org: &str) -> PathBuf {
    let own = super::directory::org_dir(org);
    if super::directory::valid_id(org) && !super::directory::is_personal_org(org) && own.join("org.json").is_file() { own.join("activity") } else { root() }
}

/// Every folder with lines
fn roots() -> Vec<PathBuf> {
    let orgs = std::fs::read_dir(super::directory::org_dir("")).into_iter().flatten().flatten().map(|entry| entry.path().join("activity")).filter(|dir| dir.is_dir());
    let mut roots: Vec<PathBuf> = std::iter::once(root()).chain(orgs).collect();
    roots.sort();
    roots
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A request without a session belongs to the local owner.
fn defaults(line: &mut Map<String, Value>) {
    let user = line.entry("user").or_insert_with(|| json!(super::directory::LOCAL_USER));
    let org = super::directory::personal_org(user.as_str().unwrap_or(super::directory::LOCAL_USER));
    line.entry("org").or_insert_with(|| json!(org));
}

fn owned(mut line: Value) -> Result<Value> {
    defaults(line.as_object_mut().context("Activity object")?);
    Ok(line)
}

fn with_owner(line: &mut Map<String, Value>) {
    of_session(line);
    if line.get("made_by").is_some_and(|by| by.is_null() || Some(by) == line.get("user")) { line.remove("made_by"); }
}

fn of_session(line: &mut Map<String, Value>) {
    let Some(session) = line.get("session").and_then(Value::as_str).map(str::to_string) else { return defaults(line) };
    let header = super::store_for(&session).header(&session).ok().flatten().unwrap_or_else(|| super::SessionHeader { id: session.clone(), ..Default::default() });
    line.entry("org").or_insert_with(|| json!(super::directory::org_of(&header)));
    line.entry("user").or_insert_with(|| json!(super::directory::owner_of(&header)));
}

/// Records one action. Never fails the caller: a line that cannot be written is logged and dropped
pub fn record(line: Value) {
    if let Err(e) = write(line) {
        tracing::warn!("⚠️ [Activity] A line was not recorded: {:#}", e);
    }
}

fn write(line: Value) -> Result<()> {
    let Value::Object(mut line) = line else { anyhow::bail!("an activity line is an object") };
    line.entry("ts").or_insert_with(|| json!(now()));
    line.entry("id").or_insert_with(|| json!(format!("act_{}", uuid::Uuid::new_v4().simple())));
    with_owner(&mut line);
    let ts = line["ts"].as_str().unwrap_or_default().to_string();
    let (month, day) = (ts.get(..7).unwrap_or("0000-00").to_string(), ts.get(..10).unwrap_or("0000-00-00").to_string());
    let line = Value::Object(line);
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let root = root_of(line["org"].as_str().unwrap_or_default());
    let dir = root.join(&month);
    std::fs::create_dir_all(&dir)?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).read(true).open(dir.join(format!("{day}.jsonl")))?;
    // A line that a stop cut off must not take this one with it
    let mut last = [b'\n'];
    if file.metadata()?.len() > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
    }
    let start = if last == *b"\n" { "" } else { "\n" };
    writeln!(file, "{start}{}", serde_json::to_string(&line)?)?;
    for path in [dir.join("month.json"), root.join("overview.json")] {
        let mut totals: Value = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}));
        add(&mut totals, &line);
        save(&path, &totals)?;
    }
    super::backends::records::put("activity", line["id"].as_str().context("activity id")?, line["org"].as_str().unwrap_or_default(), &serde_json::to_string(&line)?)?;
    Ok(())
}

fn save(path: &PathBuf, value: &Value) -> Result<()> {
    let temp = super::part_of(path);
    std::fs::write(&temp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

fn bump(slot: &mut Value, key: &str, by: u64) {
    let current = slot.get(key).and_then(Value::as_u64).unwrap_or(0);
    slot[key] = json!(current + by);
}

/// Adds one line to a totals object
fn add(totals: &mut Value, line: &Value) {
    if !totals.is_object() {
        *totals = json!({});
    }
    let kind = line["kind"].as_str().unwrap_or("other");
    let n = |key: &str| line.get(key).and_then(Value::as_u64).unwrap_or(0);
    bump(totals, "actions", 1);
    let first = totals.get("first").and_then(Value::as_str).map(str::to_string);
    let ts = line["ts"].as_str().unwrap_or_default();
    if first.as_deref().is_none_or(|f| ts < f) {
        totals["first"] = json!(ts);
    }
    totals["last"] = json!(ts);
    bump(&mut totals["kinds"], kind, 1);
    // Per model, agent, automation, tool, org, user and project: counts, tokens, time
    for (group, key) in [("models", "model"), ("agents", "agent"), ("automations", "automation"), ("tools", "tool"), ("orgs", "org"), ("users", "user"), ("projects", "project")] {
        let Some(name) = line.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
        let slot = &mut totals[group][name];
        bump(slot, "actions", 1);
        bump(slot, "input_tokens", n("input_tokens"));
        bump(slot, "output_tokens", n("output_tokens"));
        bump(slot, "ms", n("ms"));
    }
    bump(totals, "input_tokens", n("input_tokens"));
    bump(totals, "output_tokens", n("output_tokens"));
    bump(totals, "lines_added", n("added"));
    bump(totals, "lines_removed", n("removed"));
    if kind == "command" {
        match line["command"].as_str() {
            Some("git commit") => bump(totals, "commits", 1),
            Some("git push") => bump(totals, "pushes", 1),
            _ => {}
        }
    }
}

/// Adds the totals of one folder to those of another: numbers are added, the first and the last time kept
fn join(into: &mut Value, from: &Value) {
    let Some(fields) = from.as_object() else { return };
    if !into.is_object() { *into = json!({}); }
    for (key, value) in fields {
        let slot = &mut into[key.as_str()];
        if let Some(more) = value.as_u64() {
            *slot = json!(slot.as_u64().unwrap_or(0) + more);
        } else if let Some(ts) = value.as_str() {
            let keep = slot.as_str().is_some_and(|known| if key == "first" { known <= ts } else { known >= ts });
            if !keep { *slot = json!(ts); }
        } else if value.is_object() {
            join(slot, value);
        }
    }
}

/// A file of totals of every folder, together
fn read_totals(file: impl AsRef<std::path::Path>) -> Value {
    let mut all = json!({});
    for root in roots() {
        if let Some(totals) = std::fs::read(root.join(file.as_ref())).ok().and_then(|body| serde_json::from_slice(&body).ok()) { join(&mut all, &totals); }
    }
    all
}

/// The lines of one day (`yyyy-mm-dd`), oldest first
fn database_lines() -> Result<Option<Vec<Value>>> {
    if super::backends::records::default_files_primary()? { return Ok(None); }
    let read = |(id, body): (String, String)| {
        let line = serde_json::from_str(&body).ok().and_then(|line| owned(line).ok());
        let line = line.filter(|line| line["ts"].as_str().is_some_and(|ts| chrono::DateTime::parse_from_rfc3339(ts).is_ok()));
        if line.is_none() { super::unreadable::name("activity", &id); }
        line
    };
    let mut lines: Vec<Value> = super::backends::records::list_with_ids("activity")?.into_iter().filter_map(read).collect();
    lines.sort_by(|a, b| a["ts"].as_str().cmp(&b["ts"].as_str()).then_with(|| a["id"].as_str().cmp(&b["id"].as_str())));
    Ok(Some(lines))
}

fn totals(lines: &[Value]) -> Value {
    let mut value = json!({});
    for line in lines { add(&mut value, line); }
    value
}

fn native_identity(line: &Value) -> Result<(&str, &str)> {
    let id = line["id"].as_str().context("Activity id")?;
    anyhow::ensure!(!id.is_empty() && id.len() <= 255, "Invalid activity id");
    let ts = line["ts"].as_str().context("Activity timestamp")?;
    chrono::DateTime::parse_from_rfc3339(ts)?;
    let date = ts.get(..10).context("Activity date")?;
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")?;
    anyhow::ensure!(line["kind"].as_str().is_some_and(|kind| !kind.is_empty()), "Activity kind");
    anyhow::ensure!(line["user"].is_string(), "Activity user");
    anyhow::ensure!(line["org"].is_string(), "Activity organisation");
    Ok((id, date))
}

fn native_lines() -> Result<(Vec<Value>, Vec<PathBuf>)> {
    let mut paths = Vec::new();
    for root in roots() {
        let months = match std::fs::read_dir(root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for month in months {
            let month = month?;
            if !month.file_type()?.is_dir() { continue; }
            for day in std::fs::read_dir(month.path())? {
                let day = day?;
                if day.file_type()?.is_file() && day.path().extension().is_some_and(|extension| extension == "jsonl") { paths.push(day.path()); }
            }
        }
    }
    paths.sort();
    let mut lines = std::collections::BTreeMap::new();
    for path in &paths {
        for text in std::fs::read_to_string(path)?.lines().filter(|text| !text.trim().is_empty()) {
            let line = owned(serde_json::from_str(text)?)?;
            let (id, date) = native_identity(&line)?;
            anyhow::ensure!(path.file_stem().and_then(|name| name.to_str()) == Some(date) && path.parent().and_then(|parent| parent.file_name()).and_then(|name| name.to_str()) == date.get(..7), "Activity date does not match native file");
            anyhow::ensure!(lines.insert(id.to_string(), line).is_none(), "Duplicate native activity id");
        }
    }
    Ok((lines.into_values().collect(), paths))
}

/// Explicit native snapshot for offline copy; does not read the configured database.
/// All other writers, including other processes, must be stopped by the caller.
pub fn native_snapshot() -> Result<Vec<Value>> {
    let _guard = WRITE.lock().unwrap_or_else(|error| error.into_inner());
    Ok(native_lines()?.0)
}

fn native_totals(lines: &[Value]) -> Value {
    let mut value = totals(lines);
    if let (Some(first), Some(last)) = (lines.first(), lines.last()) {
        value["first"] = first["ts"].clone();
        value["last"] = last["ts"].clone();
    }
    value
}

/// Merges by activity id and rebuilds local day files/totals without routing or replicas.
/// Requires idle writers; a later file error does not roll earlier replacements back.
pub fn merge_native(incoming: &[Value]) -> Result<()> {
    let _guard = WRITE.lock().unwrap_or_else(|error| error.into_inner());
    let (existing, paths) = native_lines()?;
    let mut lines: std::collections::BTreeMap<String, Value> = existing.into_iter().map(|line| (line["id"].as_str().unwrap_or_default().to_string(), line)).collect();
    let mut seen = std::collections::BTreeSet::new();
    for item in incoming {
        let line = owned(item.clone())?;
        let (id, _) = native_identity(&line)?;
        anyhow::ensure!(seen.insert(id.to_owned()), "Duplicate incoming activity id");
        lines.insert(id.into(), line);
    }
    let mut days: std::collections::BTreeMap<PathBuf, Vec<Value>> = paths.into_iter().map(|path| (path, Vec::new())).collect();
    let mut months: std::collections::BTreeMap<PathBuf, Vec<Value>> = days.keys().filter_map(|path| path.parent().map(|parent| (parent.to_path_buf(), Vec::new()))).collect();
    let mut ordered = lines.into_values().map(|line| {
        let time = chrono::DateTime::parse_from_rfc3339(line["ts"].as_str().context("Activity timestamp")?)?;
        Ok((time, line))
    }).collect::<Result<Vec<_>>>()?;
    ordered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1["id"].as_str().cmp(&b.1["id"].as_str())));
    let all: Vec<Value> = ordered.into_iter().map(|(_, line)| line).collect();
    // Every month/day/group is a subset: bounding whole-copy sums also bounds their totals.
    for field in ["input_tokens", "output_tokens", "ms", "added", "removed"] {
        all.iter().try_fold(0u64, |sum, line| sum.checked_add(line[field].as_u64().unwrap_or(0)).context("Activity totals overflow"))?;
    }
    let mut folders: std::collections::BTreeMap<PathBuf, Vec<Value>> = [(root(), Vec::new())].into();
    for line in &all {
        let (_, date) = native_identity(line)?;
        let root = root_of(line["org"].as_str().unwrap_or_default());
        folders.entry(root.clone()).or_default().push(line.clone());
        let month = root.join(date.get(..7).context("Activity month")?);
        days.entry(month.join(format!("{date}.jsonl"))).or_default().push(line.clone());
        months.entry(month).or_default().push(line.clone());
    }
    for (path, lines) in days {
        std::fs::create_dir_all(path.parent().context("Activity day folder")?)?;
        let mut body = String::new();
        for line in lines { body.push_str(&serde_json::to_string(&line)?); body.push('\n'); }
        let temporary = super::part_of(&path);
        std::fs::write(&temporary, body)?;
        std::fs::rename(temporary, path)?;
    }
    for (dir, lines) in months { std::fs::create_dir_all(&dir)?; save(&dir.join("month.json"), &native_totals(&lines))?; }
    for (root, lines) in folders { std::fs::create_dir_all(&root)?; save(&root.join("overview.json"), &native_totals(&lines))?; }
    Ok(())
}

/// The lines of one day's file; when some cannot be read, the others, and the file is named
fn day_lines(path: &std::path::Path) -> Vec<Value> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let body = match std::fs::read(path) {
        Ok(body) => body,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => { super::unreadable::name("activity", &name); return Vec::new() }
    };
    let texts: Vec<&[u8]> = body.split(|byte| *byte == b'\n').filter(|line| !line.trim_ascii().is_empty()).collect();
    let lines: Vec<Value> = texts.iter().filter_map(|line| owned(serde_json::from_slice(line).ok()?).ok()).collect();
    if lines.len() < texts.len() { super::unreadable::name("activity", &name); } else { super::unreadable::forget("activity", &name); }
    lines
}

pub fn day(date: &str) -> Result<Vec<Value>> {
    if let Some(lines) = database_lines()? {
        return Ok(lines.into_iter().filter(|line| line["ts"].as_str().is_some_and(|ts| ts.starts_with(date))).collect());
    }
    let mut lines: Vec<Value> = roots().iter().flat_map(|root| day_lines(&root.join(date.get(..7).unwrap_or_default()).join(format!("{date}.jsonl")))).collect();
    // By the moment, as times may name different zones; what has the same one stays in the order of its file
    lines.sort_by_cached_key(|line| line["ts"].as_str().and_then(|ts| chrono::DateTime::parse_from_rfc3339(ts).ok()).map(|time| time.timestamp_micros()));
    Ok(lines)
}

/// Model use from `from` to `to` (days, both included): one row per user and model with the model
/// calls, input and output tokens and time, from the `model_call` lines; only the lines of `org` and
/// of `user` when given. Rows sorted by user, then model.
pub fn usage(from: chrono::NaiveDate, to: chrono::NaiveDate, org: Option<&str>, user: Option<&str>) -> Result<Vec<Value>> {
    let mut rows: std::collections::BTreeMap<(String, String), (u64, u64, u64, u64)> = std::collections::BTreeMap::new();
    let mut add = |line: &Value| {
        if line["kind"] == "model_call" && org.is_none_or(|o| line["org"] == o) && user.is_none_or(|u| line["user"] == u) {
            let key = (line["user"].as_str().unwrap_or_default().to_string(), line["model"].as_str().unwrap_or_default().to_string());
            let row = rows.entry(key).or_default();
            row.0 += 1;
            row.1 += line["input_tokens"].as_u64().unwrap_or(0);
            row.2 += line["output_tokens"].as_u64().unwrap_or(0);
            row.3 += line["ms"].as_u64().unwrap_or(0);
        }
    };
    if let Some(lines) = database_lines()? {
        for line in &lines {
            let date = line["ts"].as_str().and_then(|ts| ts.get(..10))
                .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
            if date.is_some_and(|date| from <= date && date <= to) {
                add(line);
            }
        }
    } else {
        let mut date = from;
        while date <= to {
            for line in day(&date.format("%Y-%m-%d").to_string())? {
                add(&line);
            }
            let Some(next) = date.succ_opt() else { break };
            date = next;
        }
    }
    Ok(rows.into_iter()
        .map(|((user, model), (requests, input, output, ms))| json!({ "user": user, "model": model, "requests": requests, "input_tokens": input, "output_tokens": output, "ms": ms }))
        .collect())
}

/// The totals of one month (`yyyy-mm`)
pub fn month(month: &str) -> Result<Value> {
    if let Some(lines) = database_lines()? { return Ok(totals(&lines.into_iter().filter(|line| line["ts"].as_str().is_some_and(|ts| ts.starts_with(month))).collect::<Vec<_>>())); }
    Ok(read_totals(PathBuf::from(month).join("month.json")))
}

/// All-time totals
pub fn overview() -> Result<Value> {
    if let Some(lines) = database_lines()? { return Ok(totals(&lines)); }
    Ok(read_totals("overview.json"))
}

/// Rebuilds local totals from the current primary's activity lines; returns the lines read.
pub fn rebuild() -> Result<u64> {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(lines) = database_lines()? {
        let mut files: std::collections::BTreeMap<PathBuf, Vec<Value>> = [(root().join("overview.json"), Vec::new())].into();
        for line in &lines {
            let month = line["ts"].as_str().and_then(|ts| ts.get(..7)).context("Activity timestamp")?;
            let root = root_of(line["org"].as_str().unwrap_or_default());
            for file in [root.join(month).join("month.json"), root.join("overview.json")] { files.entry(file).or_default().push(line.clone()); }
        }
        for (file, items) in files { std::fs::create_dir_all(file.parent().context("Activity folder")?)?; save(&file, &totals(&items))?; }
        return Ok(lines.len() as u64);
    }
    roots().iter().map(|root| rebuild_folder(root)).sum()
}

/// The totals of one folder from its day files
fn rebuild_folder(root: &std::path::Path) -> Result<u64> {
    let mut overview = json!({});
    let mut lines = 0;
    let mut months: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    months.sort();
    for dir in months {
        let mut totals = json!({});
        let mut days: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect();
        days.sort();
        for day in days {
            for line in day_lines(&day) {
                add(&mut totals, &line);
                add(&mut overview, &line);
                lines += 1;
            }
        }
        save(&dir.join("month.json"), &totals)?;
    }
    if lines > 0 || root.is_dir() { save(&root.join("overview.json"), &overview)?; }
    Ok(lines)
}

/// The git activity of a command run by a tool: each `git commit` and `git push` it holds, in order,
/// also after other commands (`git add a; git commit -m x; git push`)
pub fn git_commands(command: &str) -> Vec<&'static str> {
    let words: Vec<&str> = command.split_whitespace().map(|w| w.trim_matches(|c| c == ';' || c == '&' || c == '|')).collect();
    let mut found = Vec::new();
    for at in words.iter().enumerate().filter(|(_, w)| **w == "git").map(|(i, _)| i) {
        // `git -C dir commit …`: the first word after git that is not an option or its value
        let mut rest = words[at + 1..].iter();
        while let Some(word) = rest.next() {
            if *word == "-C" || *word == "-c" {
                rest.next();
                continue;
            }
            if word.starts_with('-') {
                continue;
            }
            match *word {
                "push" => found.push("git push"),
                "commit" => found.push("git commit"),
                _ => {}
            }
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(test)]
    mod successful_reads {
        use serde_json::Value;
        pub(super) fn day(date: &str) -> Vec<Value> { super::super::day(date).expect("day read") }
        pub(super) fn month(date: &str) -> Value { super::super::month(date).expect("month read") }
        pub(super) fn overview() -> Value { super::super::overview().expect("overview read") }
        pub(super) fn usage(from: chrono::NaiveDate, to: chrono::NaiveDate, org: Option<&str>, user: Option<&str>) -> Vec<Value> { super::super::usage(from, to, org, user).expect("usage read") }
    }
    use successful_reads::{day, month, overview, usage};

    #[test]
    fn test_lines_totals_and_rebuild() -> Result<()> {
        if !crate::memory::test_home::run("memory::activity::tests::test_lines_totals_and_rebuild")? { return Ok(()); }
        let home = std::env::temp_dir().join(format!("cluaiz-activity-test-{}", uuid::Uuid::new_v4().simple()));
        TEST_ROOT.with(|r| *r.borrow_mut() = Some(home.clone()));
        record(json!({ "ts": "2026-12-03T10:00:00.000Z", "kind": "model_call", "org": "org_a", "user": "u_a", "agent": "main", "model": "qwen", "input_tokens": 100, "output_tokens": 10, "ms": 500 }));
        record(json!({ "ts": "2026-12-03T10:01:00.000Z", "kind": "file_change", "org": "org_a", "user": "u_a", "agent": "main", "path": "a.rs", "added": 5, "removed": 2 }));
        record(json!({ "ts": "2026-12-04T09:00:00.000Z", "kind": "command", "org": "org_a", "user": "u_a", "command": "git commit" }));
        record(json!({ "ts": "2027-01-01T09:00:00.000Z", "kind": "model_call", "org": "org_b", "user": "u_b", "model": "qwen", "input_tokens": 50, "output_tokens": 5 }));
        assert_eq!(day("2026-12-03").len(), 2);
        let dec = month("2026-12");
        assert_eq!((dec["actions"].as_u64(), dec["commits"].as_u64(), dec["lines_added"].as_u64()), (Some(3), Some(1), Some(5)));
        assert_eq!(dec["models"]["qwen"]["input_tokens"], 100);
        let all = overview();
        assert_eq!((all["actions"].as_u64(), all["input_tokens"].as_u64()), (Some(4), Some(150)));
        assert_eq!(all["orgs"]["org_b"]["actions"], 1);
        // The totals come back the same from the day files
        std::fs::remove_file(home.join("overview.json")).unwrap();
        assert_eq!(rebuild().unwrap(), 4);
        assert_eq!(overview()["input_tokens"], 150);
        assert_eq!(overview()["first"], "2026-12-03T10:00:00.000Z");
        assert_eq!(git_commands("git -C repo commit -m x"), ["git commit"]);
        assert_eq!(git_commands("cd a && git push origin main"), ["git push"]);
        assert!(git_commands("git status").is_empty());
        assert_eq!(git_commands("git add a.txt; git commit -m x"), ["git commit"]);
        assert_eq!(git_commands("git add . && git commit -m x && git push"), ["git commit", "git push"]);
        // Usage: model calls per user and model in a range, by organisation
        record(json!({ "ts": "2026-12-03T11:00:00.000Z", "kind": "model_call", "org": "org_a", "user": "u_a", "model": "qwen", "input_tokens": 20, "output_tokens": 2, "ms": 100 }));
        let d = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let rows = usage(d("2026-12-01"), d("2027-01-31"), None, None);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0]["user"].as_str(), rows[0]["requests"].as_u64(), rows[0]["input_tokens"].as_u64(), rows[0]["ms"].as_u64()), (Some("u_a"), Some(2), Some(120), Some(600)));
        assert_eq!(usage(d("2026-12-01"), d("2026-12-31"), Some("org_b"), None).len(), 0);
        assert_eq!(usage(d("2027-01-01"), d("2027-01-01"), Some("org_b"), Some("u_b"))[0]["output_tokens"], 5);
        let _ = std::fs::remove_dir_all(home);
            Ok(())
    }
}

#[cfg(test)]
#[path = "test_activity_primary.rs"]
mod primary_tests;

#[cfg(test)]
#[path = "test_activity_copy.rs"]
mod copy_tests;
