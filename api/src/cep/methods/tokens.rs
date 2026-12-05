//! `tokens.*`: the API keys in permission.json. Keys and auth on/off are the user's settings;
//! these methods never turn auth on or off. Each key has a name and acts as its own user
//! `u_token_<name>`; only the owner manages keys (owner decision 2026-12-04).

use crate::cep::CallCtx;
use cluaiz_cep::{Call, CepError, Meta, NoParams, Registry, Scope};
use cluaiz_security::permission_schema::ApiAuth;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

/// At most this many API keys at once

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    /// The key's name: 1 to 40 letters, digits, - or _, unique; the key acts as the user `u_token_<name>`.
    /// Default: the first free `key<N>`
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Revoke {
    /// The key itself, its name, or its masked form (at least 4 visible trailing characters)
    #[serde(default)]
    token: Option<String>,
    /// Or its position in `tokens.list`, from 1
    #[serde(default)]
    index: Option<usize>,
}

fn keys(auth: &ApiAuth) -> Value {
    json!({ "tokens": auth.tokens, "api_auth_required": auth.required })
}

fn save_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("settings_not_saved", format!("permission.json could not be saved: {e}"))
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "tokens.list",
            Meta::new(Scope::Admin, "The API keys with their names, and whether API authentication is required").owner_only().no_mcp().example(
                json!({}),
                json!({ "tokens": [{ "name": "ci-bot", "token": "sk-cluaiz-1f0c…" }], "api_auth_required": false }),
            ),
            |ctx: CallCtx, _: Call, _: NoParams| async move { Ok(keys(&ctx.state.permission_schema.read().await.api_auth)) },
        )
        .add(
            "tokens.create",
            Meta::new(Scope::Admin, "Makes a new named API key (at most `auth.max_api_keys`, default 5); the key acts as its own user u_token_<name>")
                .owner_only()
                .no_mcp()
                .idempotent(false)
                .error(-32005, "token_limit", "There are `auth.max_api_keys` keys already: revoke one first or raise the setting")
                .error(-32602, "invalid_params", "The name is not valid or is used by another key")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(
                json!({ "name": "ci-bot" }),
                json!({ "token": "sk-cluaiz-1f0c…", "name": "ci-bot", "user": "u_token_ci_bot", "tokens": [{ "name": "ci-bot", "token": "sk-cluaiz-1f0c…" }], "api_auth_required": false }),
            ),
            |ctx: CallCtx, _: Call, p: Create| async move {
                let mut schema = ctx.state.permission_schema.read().await.clone();
                let max = cluaiz_core::Settings::current().auth.max_api_keys;
                if schema.api_auth.tokens.len() >= max {
                    return Err(CepError::conflict("token_limit", format!("At most {max} API keys (setting auth.max_api_keys); revoke one first")));
                }
                let token = ApiAuth::generate_token();
                let name = p.name.map(|n| n.trim().to_string()).unwrap_or_else(|| schema.api_auth.next_name());
                schema.api_auth.add_token(&name, token.clone()).map_err(|e| CepError::invalid_params(e, Vec::new(), Some(json!({ "name": "ci-bot" }))))?;
                schema.api_auth.sanitize_tokens();
                schema.save().map_err(save_error)?;
                let mut reply = keys(&schema.api_auth);
                reply["token"] = json!(token);
                reply["user"] = json!(crate::auth::Caller::Token(name.clone()).user());
                reply["name"] = json!(name);
                *ctx.state.permission_schema.write().await = schema;
                Ok(reply)
            },
        )
        .add(
            "tokens.revoke",
            Meta::new(Scope::Admin, "Removes an API key (by position, name, key or masked key); with none left, API authentication turns off (as before)")
                .owner_only()
                .no_mcp()
                .destructive()
                .error(-32602, "invalid_params", "Neither `token` nor `index` was sent")
                .error(-32004, "token_not_found", "No key matches `token`, or `index` is out of range")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(json!({ "index": 1 }), json!({ "revoked_token": "sk-cluaiz-1f0c…", "tokens": [], "api_auth_required": false })),
            |ctx: CallCtx, _: Call, p: Revoke| async move {
                let target = match (p.index, p.token) {
                    (Some(index), _) => index.to_string(),
                    (None, Some(token)) => token.trim().to_string(),
                    (None, None) => return Err(CepError::invalid_params("Send `token` or `index`", Vec::new(), Some(json!({ "index": 1 })))),
                };
                let mut schema = ctx.state.permission_schema.read().await.clone();
                let revoked = schema.api_auth.remove_token(&target).map_err(|e| CepError::not_found("token_not_found", e))?;
                if schema.api_auth.tokens.is_empty() {
                    // No keys left would lock every client out
                    schema.api_auth.required = false;
                    tracing::warn!("⚠️ All API tokens revoked: Automatically disabled api_auth.required to prevent engine lockout.");
                }
                schema.save().map_err(save_error)?;
                let mut reply = keys(&schema.api_auth);
                reply["revoked_token"] = json!(revoked);
                *ctx.state.permission_schema.write().await = schema;
                Ok(reply)
            },
        );
}
