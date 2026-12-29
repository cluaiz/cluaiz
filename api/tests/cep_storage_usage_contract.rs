//! `storage.usage`, `config` section `delete`, and `models.delete` mode validation through `/v1/cep`.
#[path = "support/home.rs"]
mod home;
use anyhow::Result;
use home::{isolated, OWNER};
use serde_json::{json, Value};

#[test]
fn storage_usage_and_delete_config_contract() -> Result<()> {
    isolated("storage_usage_and_delete_config_contract", |w| async move {
        let made = w
            .ok(OWNER, "tokens.create", json!({ "name": "reader", "scopes": ["read", "write"] }))
            .await?;
        let key = made["token"].as_str().unwrap_or_default().to_string();

        // 1. Non-owner calling storage.usage is refused with forbidden (-32002).
        let denied = w.reply(&key, "storage.usage", json!({})).await?;
        assert_eq!(denied["error"]["code"], -32002, "{denied}");
        assert_eq!(denied["error"]["data"]["type"], "forbidden", "{denied}");

        // 2. Owner calling storage.usage with unknown kind is refused (-32602).
        let bad_kind = w.reply(OWNER, "storage.usage", json!({ "kind": "bogus" })).await?;
        assert_eq!(bad_kind["error"]["code"], -32602, "{bad_kind}");

        // Seed a backup file so `backups` has bytes and appears in `largest`.
        let backup = w.home.join("backups").join("b1.zip");
        std::fs::create_dir_all(backup.parent().unwrap())?;
        std::fs::write(&backup, vec![7u8; 4096])?;

        // 3. Owner calling storage.usage answers immediately, then finishes in the background.
        let mut snap: Value = w.ok(OWNER, "storage.usage", json!({})).await?;
        assert!(snap.get("largest").is_none(), "{snap}");
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while snap["counting"] == true && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            snap = w.ok(OWNER, "storage.usage", json!({})).await?;
        }
        assert_eq!(snap["counting"], false, "{snap}");
        assert!(snap["counted_at"].is_string(), "{snap}");
        let kinds = snap["kinds"].as_array().unwrap();
        assert_eq!(kinds.len(), 10, "{snap}");
        let sum: u64 = kinds.iter().map(|k| k["bytes"].as_u64().unwrap_or(0)).sum();
        assert_eq!(snap["used_bytes"].as_u64(), Some(sum), "{snap}");
        assert!(snap.get("largest").is_none(), "{snap}");

        let with_kind = w.ok(OWNER, "storage.usage", json!({ "kind": "backups" })).await?;
        let largest = with_kind["largest"].as_array().unwrap();
        assert_eq!(largest.len(), 1, "{with_kind}");
        assert_eq!(largest[0]["name"], "b1.zip", "{with_kind}");
        assert_eq!(largest[0]["bytes"], 4096, "{with_kind}");

        // 4. Delete config defaults to bin, saves permanent and back to bin, rejects bad mode.
        let def = w.ok(OWNER, "config.get", json!({ "section": "delete" })).await?;
        assert_eq!(def["delete"]["mode"], "bin", "{def}");
        let perm = w
            .ok(OWNER, "config.set", json!({ "section": "delete", "patch": { "mode": "permanent" } }))
            .await?;
        assert_eq!(perm["delete"]["mode"], "permanent", "{perm}");
        let bad_cfg = w
            .reply(OWNER, "config.set", json!({ "section": "delete", "patch": { "mode": "ask" } }))
            .await?;
        assert_eq!(bad_cfg["error"]["code"], -32602, "{bad_cfg}");
        let back = w
            .ok(OWNER, "config.set", json!({ "section": "delete", "patch": { "mode": "bin" } }))
            .await?;
        assert_eq!(back["delete"]["mode"], "bin", "{back}");

        // 5. models.delete with bad mode is refused (-32602).
        let bad_del = w
            .reply(OWNER, "models.delete", json!({ "model": "nonexistent", "mode": "ask" }))
            .await?;
        assert_eq!(bad_del["error"]["code"], -32602, "{bad_del}");
        Ok(())
    })
}
