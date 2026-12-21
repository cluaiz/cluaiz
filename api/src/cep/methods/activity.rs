//! `activity.*`: what happened, by day, month and in all (`cluaiz_agents::memory::activity`):
//! model calls with tokens and time, tool steps, files touched, git commits and pushes, agent runs,
//! automation runs, sessions made and deleted. The owner sees everything; another user sees their own lines and the
//! totals are not shown to them.

use super::sessions::user_of;
use crate::cep::CallCtx;
use cluaiz_agents::memory::activity;
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DayParams {
    /// `yyyy-mm-dd` (UTC); today when left out
    #[serde(default)]
    date: Option<String>,
    /// Only lines of this organisation
    #[serde(default)]
    org_id: Option<String>,
    /// Only lines of this kind (`model_call`, `tool_call`, `file_change`, `command`, `agent_run`, `automation_run`, …)
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MonthParams {
    /// `yyyy-mm` (UTC); this month when left out
    #[serde(default)]
    month: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UsageParams {
    /// First day, `yyyy-mm-dd` (UTC)
    from: String,
    /// Last day, `yyyy-mm-dd` (UTC), included; at most `ops.usage_max_days` after `from`
    to: String,
    /// Only this organisation
    #[serde(default)]
    org_id: Option<String>,
    /// Only this user (a user other than the owner always gets only their own rows)
    #[serde(default)]
    user: Option<String>,
    /// `json` (default) or `csv`
    #[serde(default)]
    format: Option<String>,
}

/// Usage rows as CSV with a header line
fn usage_csv(rows: &[Value]) -> String {
    let mut out = String::from("user,model,requests,input_tokens,output_tokens,ms\n");
    for r in rows {
        let field = |k: &str| {
            let text = r[k].as_str().map(str::to_string).unwrap_or_else(|| r[k].to_string());
            if text.contains([',', '"', '\n']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
        };
        out.push_str(&["user", "model", "requests", "input_tokens", "output_tokens", "ms"].map(field).join(","));
        out.push('\n');
    }
    out
}

fn valid(text: &str, len: usize) -> bool {
    text.len() == len && text.chars().all(|c| c.is_ascii_digit() || c == '-')
}

pub fn register(registry: &mut Registry<CallCtx>) {
    let totals = json!({ "actions": 42, "input_tokens": 51200, "output_tokens": 3100, "commits": 2, "pushes": 1, "lines_added": 0, "kinds": { "model_call": 20, "tool_call": 18 }, "models": { "qwen3-4b-gguf-Q4_K_M": { "actions": 20, "input_tokens": 51200, "output_tokens": 3100, "ms": 64000 } } });
    registry
        .add(
            "activity.day",
            Meta::new(Scope::Read, "The actions of one day, oldest first: model calls, tool steps, files, git commands, agent runs, automation runs, sessions")
                .error(-32602, "invalid_params", "`date` is not yyyy-mm-dd")
                .example(
                    json!({ "date": "2026-12-03" }),
                    json!({ "date": "2026-12-03", "lines": [{ "ts": "2026-12-03T10:15:02.000Z", "kind": "model_call", "session": "s1", "org": "org_u_owner", "user": "u_owner", "agent": "main", "model": "qwen3-4b-gguf-Q4_K_M", "where": "local", "input_tokens": 1489, "output_tokens": 13, "ms": 1535 }] }),
                ),
            |_: CallCtx, call: Call, p: DayParams| async move {
                let date = p.date.unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
                if !valid(&date, 10) {
                    return Err(CepError::invalid_params("`date` is yyyy-mm-dd", Vec::new(), None));
                }
                let (owner, user, day) = (call.principal.owner, user_of(&call), date.clone());
                let lines = tokio::task::spawn_blocking(move || {
                    activity::day(&day).map(|lines| lines
                        .into_iter()
                        .filter(|l| owner || l["user"] == user.as_str())
                        .filter(|l| p.org_id.as_deref().is_none_or(|o| l["org"] == o))
                        .filter(|l| p.kind.as_deref().is_none_or(|k| l["kind"] == k))
                        .collect::<Vec<Value>>())
                })
                .await
                .map_err(|_| CepError::internal("activity.day"))?.map_err(|_| CepError::internal("activity store"))?;
                Ok(json!({ "date": date, "lines": lines }))
            },
        )
        .add(
            "activity.month",
            Meta::new(Scope::Read, "Totals of one month: actions by kind, tokens and time per model, agent, automation, tool, organisation, user and project, lines of code, commits and pushes")
                .owner_only()
                .error(-32602, "invalid_params", "`month` is not yyyy-mm")
                .example(json!({ "month": "2026-12" }), json!({ "month": "2026-12", "totals": totals.clone() })),
            |_: CallCtx, _: Call, p: MonthParams| async move {
                let month = p.month.unwrap_or_else(|| chrono::Utc::now().format("%Y-%m").to_string());
                if !valid(&month, 7) {
                    return Err(CepError::invalid_params("`month` is yyyy-mm", Vec::new(), None));
                }
                let read_month = month.clone();
                let totals = tokio::task::spawn_blocking(move || activity::month(&read_month)).await.map_err(|_| CepError::internal("activity.month"))?.map_err(|_| CepError::internal("activity store"))?;
                Ok(json!({ "month": month, "totals": totals }))
            },
        )
        .add(
            "usage.get",
            Meta::new(Scope::Read, "Model use in a range of days: requests, input and output tokens and time per user and model, from the activity lines; as JSON rows or CSV. The owner sees every user; another user only their own rows")
                .error(-32602, "invalid_params", "A day is not yyyy-mm-dd, `to` is before `from`, the range is longer than `ops.usage_max_days`, or `format` is unknown")
                .example(
                    json!({ "from": "2026-12-01", "to": "2026-12-31", "org_id": "org_u_owner" }),
                    json!({ "from": "2026-12-01", "to": "2026-12-31", "rows": [{ "user": "u_owner", "model": "qwen3-4b-gguf-Q4_K_M", "requests": 20, "input_tokens": 51200, "output_tokens": 3100, "ms": 64000 }] }),
                ),
            |_: CallCtx, call: Call, p: UsageParams| async move {
                let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
                let (Some(from), Some(to)) = (day(&p.from), day(&p.to)) else {
                    return Err(CepError::invalid_params("`from` and `to` are yyyy-mm-dd", Vec::new(), None));
                };
                let max = cluaiz_core::Settings::current().ops.usage_max_days as i64;
                if to < from || (to - from).num_days() >= max {
                    return Err(CepError::invalid_params(format!("`to` must be on or after `from`, at most {max} days (setting ops.usage_max_days)"), Vec::new(), None));
                }
                let csv = match p.format.as_deref() {
                    None | Some("json") => false,
                    Some("csv") => true,
                    Some(_) => return Err(CepError::invalid_params("`format` is json or csv", Vec::new(), None)),
                };
                let user = if call.principal.owner { p.user.clone() } else { Some(user_of(&call)) };
                let org = p.org_id.clone();
                let rows = tokio::task::spawn_blocking(move || activity::usage(from, to, org.as_deref(), user.as_deref()))
                    .await
                    .map_err(|_| CepError::internal("usage.get"))?.map_err(|_| CepError::internal("activity store"))?;
                if csv {
                    return Ok(json!({ "from": p.from, "to": p.to, "csv": usage_csv(&rows) }));
                }
                Ok(json!({ "from": p.from, "to": p.to, "rows": rows }))
            },
        )
        .add(
            "activity.overview",
            Meta::new(Scope::Read, "All-time totals, the same fields as a month").owner_only().example(json!({}), json!({ "totals": totals })),
            |_: CallCtx, _: Call, _: Empty| async move {
                let totals = tokio::task::spawn_blocking(activity::overview).await.map_err(|_| CepError::internal("activity.overview"))?.map_err(|_| CepError::internal("activity store"))?;
                Ok(json!({ "totals": totals }))
            },
        )
        .add(
            "activity.rebuild",
            Meta::new(Scope::Admin, "Makes every month's totals and the overview again from the day files").owner_only().example(json!({}), json!({ "lines": 1520 })),
            |_: CallCtx, _: Call, _: Empty| async move {
                let lines = tokio::task::spawn_blocking(activity::rebuild).await.map_err(|_| CepError::internal("activity.rebuild"))?.map_err(|e| {
                    tracing::warn!("⚠️ [Activity] Rebuild failed: {:#}", e);
                    CepError::internal("activity.rebuild")
                })?;
                Ok(json!({ "lines": lines }))
            },
        );
}

#[cfg(test)]
mod tests {
    #[test]
    fn usage_csv_has_a_header_and_quotes_commas() {
        let rows = vec![serde_json::json!({ "user": "u_a", "model": "m,1", "requests": 2, "input_tokens": 10, "output_tokens": 1, "ms": 5 })];
        assert_eq!(super::usage_csv(&rows), "user,model,requests,input_tokens,output_tokens,ms\nu_a,\"m,1\",2,10,1,5\n");
    }
}
