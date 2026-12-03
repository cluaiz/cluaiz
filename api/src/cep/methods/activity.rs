//! `activity.*`: what happened, by day, month and in all (`cluaiz_agents::memory::activity`):
//! model calls with tokens and time, tool steps, files touched, git commits and pushes, agent runs,
//! sessions made and deleted. The owner sees everything; another user sees their own lines and the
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
    /// Only lines of this kind (`model_call`, `tool_call`, `file_change`, `command`, `agent_run`, …)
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

fn valid(text: &str, len: usize) -> bool {
    text.len() == len && text.chars().all(|c| c.is_ascii_digit() || c == '-')
}

pub fn register(registry: &mut Registry<CallCtx>) {
    let totals = json!({ "actions": 42, "input_tokens": 51200, "output_tokens": 3100, "commits": 2, "pushes": 1, "lines_added": 0, "kinds": { "model_call": 20, "tool_call": 18 }, "models": { "qwen3-4b-gguf-Q4_K_M": { "actions": 20, "input_tokens": 51200, "output_tokens": 3100, "ms": 64000 } } });
    registry
        .add(
            "activity.day",
            Meta::new(Scope::Read, "The actions of one day, oldest first: model calls, tool steps, files, git commands, agent runs, sessions")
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
                    activity::day(&day)
                        .into_iter()
                        .filter(|l| owner || l["user"] == user.as_str())
                        .filter(|l| p.org_id.as_deref().is_none_or(|o| l["org"] == o))
                        .filter(|l| p.kind.as_deref().is_none_or(|k| l["kind"] == k))
                        .collect::<Vec<Value>>()
                })
                .await
                .map_err(|_| CepError::internal("activity.day"))?;
                Ok(json!({ "date": date, "lines": lines }))
            },
        )
        .add(
            "activity.month",
            Meta::new(Scope::Read, "Totals of one month: actions by kind, tokens and time per model, agent, tool, organisation, user and project, lines of code, commits and pushes")
                .owner_only()
                .error(-32602, "invalid_params", "`month` is not yyyy-mm")
                .example(json!({ "month": "2026-12" }), json!({ "month": "2026-12", "totals": totals.clone() })),
            |_: CallCtx, _: Call, p: MonthParams| async move {
                let month = p.month.unwrap_or_else(|| chrono::Utc::now().format("%Y-%m").to_string());
                if !valid(&month, 7) {
                    return Err(CepError::invalid_params("`month` is yyyy-mm", Vec::new(), None));
                }
                let totals = activity::month(&month);
                Ok(json!({ "month": month, "totals": totals }))
            },
        )
        .add(
            "activity.overview",
            Meta::new(Scope::Read, "All-time totals, the same fields as a month").owner_only().example(json!({}), json!({ "totals": totals })),
            |_: CallCtx, _: Call, _: Empty| async move { Ok(json!({ "totals": activity::overview() })) },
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
