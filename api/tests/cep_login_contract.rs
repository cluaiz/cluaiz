//! The login switch (`config.set` section engine, `api_auth.required`) through the real router: it
//! changes alone, the keys stay, no reply holds a key, and only the owner may change it. The other
//! settings that decide who may call the Engine and what runs without asking are the owner's too.
#[path = "support/home.rs"]
mod home;
use anyhow::Result;
use axum::{body::Body, http::Request};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};
use tower::ServiceExt;

/// The HTTP status of a call with this Authorization header, or without one
async fn status(w: &World, bearer: Option<&str>) -> Result<u16> {
    let mut request = Request::builder().method("POST").uri("/v1/cep").header("content-type", "application/json");
    if let Some(key) = bearer {
        request = request.header("authorization", format!("Bearer {key}"));
    }
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "users.me", "params": {} }).to_string();
    Ok(w.router.clone().oneshot(request.body(Body::from(body))?).await?.status().as_u16())
}

fn engine(patch: Value) -> Value {
    json!({ "section": "engine", "patch": patch })
}

#[test]
fn the_login_switch_keeps_every_key_and_is_the_owners() -> Result<()> {
    isolated("the_login_switch_keeps_every_key_and_is_the_owners", |w| async move {
        // The test home's own short keys go at the first save; these two are real ones
        w.ok(OWNER, "tokens.create", json!({ "name": "ci" })).await?;
        let made = w.ok(OWNER, "tokens.create", json!({ "name": "app", "scopes": ["read", "write"] })).await?;
        let key = made["token"].as_str().unwrap_or_default().to_string();
        assert!(key.starts_with("sk-cluaiz-"), "{made}");
        let names = |list: &Value| list["tokens"].as_array().map(|keys| keys.iter().map(|k| k["name"].clone()).collect::<Vec<_>>());

        // Login off: no key is needed, and a wrong key is still refused
        assert_eq!((status(&w, None).await?, status(&w, Some(&key)).await?, status(&w, Some("sk-cluaiz-wrong")).await?), (200, 200, 401));

        let on = w.ok(OWNER, "config.set", engine(json!({ "api_auth": { "required": true } }))).await?;
        assert_eq!(on["engine"]["api_auth"]["required"], true);
        assert_eq!(names(&on["engine"]["api_auth"]), Some(vec![json!("ci"), json!("app")]));
        assert_eq!((status(&w, None).await?, status(&w, Some(&key)).await?, status(&w, Some(OWNER)).await?), (401, 200, 200));
        assert_eq!(w.ok(OWNER, "tokens.show", json!({ "token": "app" })).await?["token"], json!(key));
        let saved: Value = serde_json::from_slice(&std::fs::read(cluaiz_core::EnvironmentManager::current().config_dir().join("permission.json"))?)?;
        assert_eq!((saved["api_auth"]["required"].clone(), saved["api_auth"]["tokens"][1]["token"].clone()), (json!(true), json!(key)));

        // A key with the read scope reads the settings, and finds no key in them
        let read = w.ok(&key, "config.get", json!({ "section": "engine" })).await?;
        assert!(!read.to_string().contains(&key), "config.get shows a key");
        assert!(!on.to_string().contains(&key), "config.set shows a key");

        // A key that may write settings changes other fields, never who may call the Engine
        for patch in [json!({ "api_auth": { "required": false } }), json!({ "api_auth": { "required": true, "tokens": [] } })] {
            assert_eq!(w.no(&key, "config.set", engine(patch)).await?, "forbidden");
        }
        w.ok(&key, "config.set", engine(json!({ "stream_telemetry": true }))).await?;

        // A bad patch saves nothing; the list as it was read may be sent back
        for bad in [json!({ "required": false, "tokens": [] }), json!({ "required": "off" }), json!([])] {
            assert_eq!(w.no(OWNER, "config.set", engine(json!({ "api_auth": bad }))).await?, "invalid_params");
        }
        assert_eq!(status(&w, None).await?, 401);
        let mut back = read["engine"]["api_auth"].clone();
        back["required"] = json!(false);
        w.ok(OWNER, "config.set", engine(json!({ "api_auth": back }))).await?;
        assert_eq!((status(&w, None).await?, status(&w, Some(&key)).await?), (200, 200));

        // Removing keys leaves the switch as it is, also with no key left; the owner's session still works
        w.ok(OWNER, "config.set", engine(json!({ "api_auth": { "required": true } }))).await?;
        for name in ["ci", "app"] {
            assert_eq!(w.ok(OWNER, "tokens.revoke", json!({ "token": name })).await?["api_auth_required"], true);
        }
        assert_eq!((status(&w, None).await?, status(&w, Some(&key)).await?, status(&w, Some(OWNER)).await?), (401, 401, 200));
        Ok(())
    })
}

/// A key with every scope is still not the owner: it cannot change who may call the Engine or what runs
/// without asking, and nothing of a refused patch is saved
#[test]
fn a_key_cannot_give_itself_more_than_the_owner_gave_it() -> Result<()> {
    isolated("a_key_cannot_give_itself_more_than_the_owner_gave_it", |w| async move {
        w.ok(OWNER, "config.set", engine(json!({ "agent_security_mode": "strict", "os_sandbox": "required" }))).await?;
        for (name, scopes) in [("writer", json!(["read", "write"])), ("all", json!(["read", "write", "exec", "admin"]))] {
            let made = w.ok(OWNER, "tokens.create", json!({ "name": name, "scopes": scopes })).await?;
            let key = made["token"].as_str().unwrap_or_default().to_string();
            let before = w.ok(OWNER, "config.get", json!({})).await?;
            for patch in [
                json!({ "oidc": { "issuer": "https://login.example.com", "audience": "app" } }),
                json!({ "key_storage": "hash" }),
                json!({ "access_log": "off" }),
                json!({ "rate_limit": { "enabled": false } }),
                json!({ "max_api_keys": 9 }),
                json!({}),
            ] {
                assert_eq!(w.no(&key, "config.set", json!({ "section": "auth", "patch": patch })).await?, "forbidden", "{name}: {patch}");
            }
            for patch in [
                json!({ "agent_security_mode": "full_access" }),
                json!({ "os_sandbox": "off" }),
                json!({ "exec": { "allow_shell": true, "without_approval": true } }),
                json!({ "lazy_load_model": false, "exec": { "without_approval": true } }),
            ] {
                assert_eq!(w.no(&key, "config.set", engine(patch.clone())).await?, "forbidden", "{name}: {patch}");
            }
            let after = w.ok(OWNER, "config.get", json!({})).await?;
            assert_eq!((&after["auth"], &after["engine"]["exec"], &after["engine"]["agent_security_mode"], &after["engine"]["os_sandbox"], &after["engine"]["lazy_load_model"]),
                (&before["auth"], &before["engine"]["exec"], &json!("strict"), &json!("required"), &before["engine"]["lazy_load_model"]));
            // Everything else stays open to a key that may write settings
            w.ok(&key, "config.set", engine(json!({ "lazy_load_model": true }))).await?;
            w.ok(&key, "config.set", json!({ "section": "kv", "patch": { "max_age_days": 20 } })).await?;
        }
        let saved = w.ok(OWNER, "config.set", json!({ "section": "auth", "patch": { "max_api_keys": 9 } })).await?;
        assert_eq!(saved["auth"]["max_api_keys"], 9);
        // Without a key while the login is off, the caller is the owner
        let request = Request::builder().method("POST").uri("/v1/cep").header("content-type", "application/json");
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "config.set", "params": engine(json!({ "agent_security_mode": "sandboxed" })) }).to_string();
        let reply = w.router.clone().oneshot(request.body(Body::from(body))?).await?;
        let reply: Value = serde_json::from_slice(&axum::body::to_bytes(reply.into_body(), usize::MAX).await?)?;
        assert_eq!(reply["result"]["engine"]["agent_security_mode"], "sandboxed", "{reply}");
        Ok(())
    })
}
