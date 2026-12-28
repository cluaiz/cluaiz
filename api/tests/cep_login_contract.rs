//! The login switch (`config.set` section engine, `api_auth.required`) through the real router: it
//! changes alone, the keys stay, no reply holds a key, and only the owner may change it. The other
//! settings that decide who may call the Engine and what runs without asking are the owner's too, and
//! so are the files that hold them.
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

/// The session token makes its reader the owner, and the settings hold the keys: a key never reaches them
/// as files, whatever its scopes, and an attachment is never one of them
#[test]
fn a_key_reaches_no_file_that_would_make_it_the_owner() -> Result<()> {
    isolated("a_key_reaches_no_file_that_would_make_it_the_owner", |w| async move {
        let home = w.home.clone();
        let at = |name: &str| home.join(name).to_string_lossy().into_owned();
        std::fs::write(home.join("session.token"), "the-owner")?;
        std::fs::create_dir_all(home.join("backups"))?;
        std::fs::write(home.join("backups/home.zip"), "keys")?;
        std::fs::write(home.join("workspace/notes.md"), "notes")?;
        std::fs::create_dir_all(home.join("other-backups"))?;
        w.ok(OWNER, "config.set", json!({ "section": "ops", "patch": { "backup_dir": at("other-backups") } })).await?;
        let made = w.ok(OWNER, "tokens.create", json!({ "name": "all" })).await?;
        let key = made["token"].as_str().unwrap_or_default().to_string();
        let permission = std::fs::read(home.join("config/permission.json"))?;

        for name in ["session.token", "config/permission.json", "config/settings.json", "backups/home.zip", "workspace/../session.token", "workspace/../config/permission.json"] {
            assert_eq!(w.no(&key, "fs.read", json!({ "path": at(name) })).await?, "forbidden", "{name}");
        }
        for name in ["session.token", "config/permission.json", "config/new.json", "other-backups/new.zip"] {
            assert_eq!(w.no(&key, "fs.write", json!({ "path": at(name), "text": "{}" })).await?, "forbidden", "{name}");
        }
        for name in ["config", "session.token", "."] {
            // `.` has no name of its own: the whole home by its folder name
            let path = if name == "." { home.to_string_lossy().into_owned() } else { at(name) };
            assert_eq!(w.no(&key, "fs.copy", json!({ "from": path, "to": at("workspace/taken") })).await?, "forbidden", "copy {name}");
            assert_eq!(w.no(&key, "fs.rename", json!({ "from": path, "to": at("workspace/taken") })).await?, "forbidden", "move {name}");
            assert_eq!(w.no(&key, "fs.delete", json!({ "path": path })).await?, "forbidden", "delete {name}");
        }
        assert_eq!(w.no(&key, "fs.rename", json!({ "from": at("workspace/notes.md"), "to": at("config/permission.json") })).await?, "forbidden");
        assert_eq!(w.no(&key, "fs.list", json!({ "path": at("config") })).await?, "forbidden");
        assert_eq!(w.no(&key, "workspace.set", json!({ "path": at("config") })).await?, "forbidden");
        assert_eq!(w.no(&key, "fs.list", json!({ "path": home.to_string_lossy() })).await?, "forbidden");
        let above = home.parent().map(|above| above.to_string_lossy().into_owned());
        let seen = w.ok(&key, "fs.list", json!({ "path": at("workspace"), "root": above, "recursive": true })).await?.to_string();
        assert!(seen.contains("notes.md") && !seen.contains("session.token") && !seen.contains("permission.json"), "{seen}");
        assert_eq!((std::fs::read(home.join("config/permission.json"))?, std::fs::read_to_string(home.join("session.token"))?), (permission, "the-owner".to_string()));

        // As a document or an attachment
        for source in [at("session.token"), at("config/permission.json")] {
            let request = Request::builder().method("POST").uri("/v1/ingest").header("content-type", "application/json").header("authorization", format!("Bearer {key}"));
            let reply = w.router.clone().oneshot(request.body(Body::from(json!({ "source": source }).to_string()))?).await?;
            assert_eq!(reply.status().as_u16(), 403, "{source}");
        }

        // Its own files stay open to the key, and everything to the owner
        assert_eq!(w.ok(&key, "fs.read", json!({ "path": at("workspace/notes.md") })).await?["text"], "notes");
        w.ok(&key, "fs.write", json!({ "path": at("workspace/new.md"), "text": "new" })).await?;
        w.ok(&key, "fs.copy", json!({ "from": at("workspace/new.md"), "to": at("workspace/copy.md") })).await?;
        w.ok(&key, "fs.delete", json!({ "path": at("workspace/copy.md") })).await?;
        assert_eq!(w.ok(OWNER, "fs.read", json!({ "path": at("session.token") })).await?["text"], "the-owner");
        w.ok(OWNER, "fs.read", json!({ "path": at("config/permission.json") })).await?;
        Ok(())
    })
}

/// A home whose keys are plain text, as before keys had names: login stays required through starts and saves,
/// the old keys open nothing, and the owner's session makes a new key and changes the switch
#[test]
fn login_stays_required_when_old_keys_cannot_be_read() -> Result<()> {
    isolated("login_stays_required_when_old_keys_cannot_be_read", |w| async move {
        let old = "sk-cluaiz-11112222333344445555666677778888";
        let file = w.home.join("config/permission.json");
        std::fs::create_dir_all(w.home.join("config"))?;
        std::fs::write(&file, json!({ "api_auth": { "required": true, "tokens": [old] } }).to_string())?;
        for _ in 0..2 {
            let w = World::started(&w.home);
            assert_eq!((status(&w, None).await?, status(&w, Some(old)).await?, status(&w, Some(OWNER)).await?), (401, 401, 200));
        }
        // Another setting is saved: the switch is saved as it is
        let first = World::started(&w.home);
        first.ok(OWNER, "config.set", engine(json!({ "stream_telemetry": true }))).await?;
        let second = World::started(&w.home);
        assert_eq!((status(&second, None).await?, status(&second, Some(old)).await?), (401, 401));
        let made = second.ok(OWNER, "tokens.create", json!({ "name": "new" })).await?;
        let new = made["token"].as_str().unwrap_or_default().to_string();
        let third = World::started(&w.home);
        assert_eq!((status(&third, None).await?, status(&third, Some(old)).await?, status(&third, Some(&new)).await?), (401, 401, 200));
        assert!(std::fs::read_to_string(w.home.join("config/permission.json.broken"))?.contains(old));
        third.ok(OWNER, "config.set", engine(json!({ "api_auth": { "required": false } }))).await?;
        assert_eq!(status(&World::started(&w.home), None).await?, 200);
        Ok(())
    })
}
