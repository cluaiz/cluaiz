//! The login switch (`config.set` section engine, `api_auth.required`) through the real router: it
//! changes alone, the keys stay, no reply holds a key, and only the owner may change it.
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
