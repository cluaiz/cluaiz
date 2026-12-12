//! `security.*`: who called the Engine with an API key, from where, and what happened (the access log),
//! and the security alerts. The Engine owns this record; the App and the CLI only show it.

use crate::auth_guard::{ACCESS, ALERTS};
use crate::cep::CallCtx;
use cluaiz_cep::{Call, CepError, Meta, NoParams, Registry, Scope};
use cluaiz_security::access_log::{AccessFilter, RESULTS};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

const MAX_LINES: usize = 1000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Access {
    /// Only this key name (`unknown` for wrong keys)
    #[serde(default)]
    key: Option<String>,
    /// Only this client address
    #[serde(default)]
    ip: Option<String>,
    /// Only this result: ok, bad_key, expired, rate_limited, source_denied, scope_denied, app_denied
    #[serde(default)]
    result: Option<String>,
    /// RFC 3339 UTC (`2026-12-06T10:00:00Z`): lines at or after
    #[serde(default)]
    from: Option<String>,
    /// RFC 3339 UTC: lines before
    #[serde(default)]
    to: Option<String>,
    /// How many of the newest matching lines (default 100, at most 1000)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AlertsList {
    /// Only alerts not marked read
    #[serde(default)]
    unread_only: bool,
    /// How many of the newest (default 100, at most 500)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MarkRead {
    /// Alert ids; empty or absent: every alert
    #[serde(default)]
    ids: Vec<u64>,
}

fn blocking<T: Send + 'static>(name: &'static str, work: impl FnOnce() -> T + Send + 'static) -> impl std::future::Future<Output = Result<T, CepError>> {
    async move { tokio::task::spawn_blocking(work).await.map_err(|_| CepError::internal(name)) }
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "security.access",
            Meta::new(Scope::Admin, "Access log lines (time, key or unknown, client address, user agent, route, result), newest first, with filters; never a key or a body")
                .owner_only()
                .no_mcp()
                .error(-32602, "invalid_params", "`result` is not a known result")
                .example(
                    json!({ "result": "bad_key", "limit": 1 }),
                    json!({ "lines": [{ "ts": "2026-12-06T10:01:00.000Z", "key": "unknown", "ip": "192.168.1.20", "user_agent": "curl/8.4", "route": "/v1/models", "result": "bad_key" }] }),
                ),
            |_: CallCtx, _: Call, p: Access| async move {
                if let Some(result) = p.result.as_deref().filter(|r| !RESULTS.contains(r)) {
                    return Err(CepError::invalid_params(format!("result '{result}' is not one of: {}", RESULTS.join(", ")), Vec::new(), Some(json!({ "result": "bad_key" }))));
                }
                let filter = AccessFilter { key: p.key, ip: p.ip, result: p.result, from: p.from, to: p.to };
                let limit = p.limit.unwrap_or(100).min(MAX_LINES);
                let lines = blocking("security.access", move || ACCESS.query(&filter, limit)).await?;
                Ok(json!({ "lines": lines }))
            },
        )
        .add(
            "security.summary",
            Meta::new(Scope::Admin, "Per key and per client address: requests, denials, counts per result and last seen; an address that never signed in with a valid key is known: false")
                .owner_only()
                .no_mcp()
                .example(
                    json!({}),
                    json!({ "keys": { "ci-bot": { "requests": 12, "denied": 1, "last_seen": "2026-12-06T10:02:00.000Z", "results": { "ok": 11, "rate_limited": 1 } } },
                            "ips": { "192.168.1.20": { "requests": 3, "denied": 3, "last_seen": "2026-12-06T10:01:00.000Z", "known": false, "results": { "bad_key": 3 } } } }),
                ),
            |_: CallCtx, _: Call, _: NoParams| async move { blocking("security.summary", || ACCESS.summary()).await },
        )
        .add(
            "security.alerts",
            Meta::new(Scope::Admin, "Security alerts (rate_limited, bad_key_burst, new_ip, expires_soon), newest first; each is also the event security.alert_raised")
                .owner_only()
                .no_mcp()
                .example(
                    json!({ "unread_only": true }),
                    json!({ "alerts": [{ "id": 3, "at": "2026-12-06T10:05:00+00:00", "kind": "new_ip", "key": "ci-bot", "ip": "192.168.1.30", "message": "API key 'ci-bot' was used from a new address 192.168.1.30", "read": false }] }),
                ),
            |_: CallCtx, _: Call, p: AlertsList| async move {
                let limit = p.limit.unwrap_or(100).min(500);
                let alerts = blocking("security.alerts", move || ALERTS.list(p.unread_only, limit)).await?;
                Ok(json!({ "alerts": alerts }))
            },
        )
        .add(
            "security.alerts_read",
            Meta::new(Scope::Admin, "Marks security alerts read (all when `ids` is empty)").owner_only().no_mcp().example(json!({ "ids": [3] }), json!({ "marked": 1 })),
            |_: CallCtx, _: Call, p: MarkRead| async move {
                let marked = blocking("security.alerts_read", move || ALERTS.mark_read(&p.ids)).await?;
                Ok(json!({ "marked": marked }))
            },
        );
}
