//! What a caller that is not the owner gets of the Cluaiz home, through the real router: the workspace and
//! the models as files, the installed tools and the instructions to read, and everything else (chats, logs,
//! stores) only by the methods that know whose it is.
#[path = "support/home.rs"]
mod home;
use anyhow::{Context, Result};
use axum::{body::Body, http::Request};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};
use std::path::Path;
use tower::ServiceExt;

const EVERY: [&str; 4] = ["read", "write", "exec", "admin"];

async fn key(w: &World, name: &str, scopes: &[&str]) -> Result<String> {
    let made = w.ok(OWNER, "tokens.create", json!({ "name": name, "scopes": scopes })).await?;
    Ok(made["token"].as_str().context("token")?.to_string())
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn put(path: &Path, body: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("parent")?)?;
    Ok(std::fs::write(path, body)?)
}

/// `/v1/ingest` of one source: the HTTP status and the answer
async fn ingest(w: &World, who: &str, source: &str) -> Result<(u16, Value)> {
    let request = Request::builder().method("POST").uri("/v1/ingest").header("content-type", "application/json").header("authorization", format!("Bearer {who}"));
    let reply = w.router.clone().oneshot(request.body(Body::from(json!({ "source": source }).to_string()))?).await?;
    let status = reply.status().as_u16();
    Ok((status, serde_json::from_slice(&axum::body::to_bytes(reply.into_body(), usize::MAX).await?)?))
}

/// Every way to touch `path` as a file is refused
async fn refused(w: &World, who: &str, path: &Path) -> Result<()> {
    let to = text(&w.home.join("workspace/taken"));
    let mut calls = vec![("fs.read", json!({ "path": text(path) })), ("fs.write", json!({ "path": text(path), "text": "x" }))];
    calls.extend([("fs.copy", json!({ "from": text(path), "to": to })), ("fs.rename", json!({ "from": text(path), "to": to })), ("fs.delete", json!({ "path": text(path) }))]);
    if path.is_dir() {
        calls.extend([("fs.mkdir", json!({ "path": text(&path.join("new")) })), ("fs.list", json!({ "path": text(path) })), ("workspace.set", json!({ "path": text(path) })), ("projects.link", json!({ "path": text(path) })), ("workspace.index", json!({ "path": text(path) }))]);
    }
    for (method, params) in calls {
        assert_eq!(w.no(who, method, params).await?, "forbidden", "{method} {}", path.display());
    }
    if path.is_file() {
        assert_eq!(ingest(w, who, &text(path)).await?.0, 403, "ingest {}", path.display());
    }
    Ok(())
}

#[test]
fn a_key_gets_the_open_parts_of_the_home_only() -> Result<()> {
    isolated("a_key_gets_the_open_parts_of_the_home_only", |w| async move {
        let home = w.home.clone();
        let chat = w.chat(OWNER, None).await?;
        w.ok(OWNER, "sessions.put_blob", json!({ "session_id": chat, "base64": "aGVsbG8=" })).await?;
        for file in ["cep-audit.jsonl", "access.jsonl", "security-alerts.json", "bin/core/a.txt", "prompts/a.md", "reports/a.md", "memory/notes/notes.jsonl"] {
            put(&home.join(file), "the owner's")?;
        }
        for file in ["tools/skills/note/SKILL.md", "models/chat/m/config.json", "CLUAIZ.md", "workspace/notes.md"] {
            put(&home.join(file), "open")?;
        }
        let (reader, all) = (key(&w, "reader", &["read"]).await?, key(&w, "all", &EVERY).await?);
        let session = cluaiz_core::EnvironmentManager::current().session_dir(&chat);
        assert!(session.join("session.json").is_file());

        for path in [session.join("session.json"), session.join("blobs"), home.join("memory"), home.join("cep-audit.jsonl"), home.join("access.jsonl"), home.join("security-alerts.json"),
            home.join("bin/core/a.txt"), home.join("prompts/a.md"), home.join("reports"), home.join("memory/notes/notes.jsonl"), home.clone()] {
            refused(&w, &all, &path).await?;
            assert!(path.exists(), "{}", path.display());
        }
        for path in [session.join("session.json"), home.join("access.jsonl")] {
            assert_eq!(w.no(&reader, "fs.read", json!({ "path": text(&path) })).await?, "forbidden");
            assert_eq!(ingest(&w, &reader, &text(&path)).await?.0, 403);
        }
        // Above the home: seen, never taken whole
        let above = home.parent().context("above")?;
        for (method, params) in [("workspace.set", json!({ "path": text(above) })), ("projects.link", json!({ "path": text(above) })), ("fs.copy", json!({ "from": text(above), "to": text(&home.join("workspace/taken")) }))] {
            assert_eq!(w.no(&all, method, params).await?, "forbidden", "{method}");
        }

        // Read by a key, changed by the owner only
        for file in ["tools/skills/note/SKILL.md", "CLUAIZ.md"] {
            let path = text(&home.join(file));
            assert_eq!(w.ok(&reader, "fs.read", json!({ "path": path })).await?["text"], "open");
            assert_eq!(w.no(&all, "fs.write", json!({ "path": path, "text": "x" })).await?, "forbidden");
            assert_eq!(w.no(&all, "fs.delete", json!({ "path": path })).await?, "forbidden");
            assert_eq!(w.no(&all, "fs.rename", json!({ "from": text(&home.join("workspace/notes.md")), "to": path })).await?, "forbidden");
        }
        // Open: the workspace and the models
        for file in ["workspace/notes.md", "models/chat/m/config.json"] {
            let path = text(&home.join(file));
            assert_eq!(w.ok(&reader, "fs.read", json!({ "path": path })).await?["text"], "open");
            assert_eq!(ingest(&w, &reader, &text(&home.join("workspace/notes.md"))).await?.0, 200);
            w.ok(&all, "fs.write", json!({ "path": path, "text": "open" })).await?;
        }
        let project = w.ok(&all, "projects.create", json!({ "name": "Report" })).await?;
        let folder = project["work_dir"].as_str().context("work_dir")?.to_string();
        w.ok(&all, "fs.write", json!({ "path": format!("{folder}/artifacts/page.html"), "text": "<p>" })).await?;
        w.ok(&all, "fs.write", json!({ "path": format!("{folder}/.agents/AGENTS.md"), "text": "Short lines" })).await?;
        w.ok(&all, "workspace.set", json!({ "path": folder })).await?;
        w.ok(&all, "workspace.set", json!({ "path": text(&home.join("workspace")) })).await?;

        // The owner is as before
        assert_eq!(w.ok(OWNER, "fs.read", json!({ "path": text(&home.join("memory/notes/notes.jsonl")) })).await?["text"], "the owner's");
        assert_eq!(ingest(&w, OWNER, &text(&home.join("prompts/a.md"))).await?.0, 200);
        w.ok(OWNER, "fs.write", json!({ "path": text(&home.join("CLUAIZ.md")), "text": "mine" })).await?;
        Ok(())
    })
}

/// A link, another spelling of a name or a network name of this machine opens nothing, and a store or a
/// folder that lies elsewhere stays closed
#[test]
fn no_other_name_opens_a_closed_file() -> Result<()> {
    isolated("no_other_name_opens_a_closed_file", |w| async move {
        let home = w.home.clone();
        let all = key(&w, "all", &EVERY).await?;
        put(&home.join("memory/long folder name/secret.txt"), "the owner's")?;
        let link = home.join("workspace/link");
        let elsewhere = home.parent().context("above")?.join(format!("{}-moved", home.file_name().context("name")?.to_string_lossy()));
        put(&elsewhere.join("a.txt"), "the owner's")?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.join("memory"), &link)?;
            std::os::unix::fs::symlink(&elsewhere, home.join("memory/moved"))?;
        }
        #[cfg(windows)]
        for (at, to) in [(link.clone(), home.join("memory")), (home.join("memory/moved"), elsewhere.clone())] {
            let done = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).args([at, to].map(|path| text(&path).trim_start_matches(r"\\?\").replace('/', "\\"))).output()?;
            assert!(done.status.success(), "{done:?}");
        }
        let mut names = vec![link.join("long folder name/secret.txt"), home.join("workspace/../memory/long folder name/secret.txt"), elsewhere.join("a.txt")];
        #[cfg(windows)]
        {
            let plain = text(&home).trim_start_matches(r"\\?\").to_string();
            let short = std::os::windows::process::CommandExt::raw_arg(&mut std::process::Command::new("cmd"), format!("/c for %I in (\"{plain}\\memory\\long folder name\") do @echo %~sI")).output()?;
            let mut others = vec![String::from_utf8_lossy(&short.stdout).trim().to_string() + r"\secret.txt", format!("{plain}\\MEMORY\\Long Folder Name\\SECRET.TXT"), format!("{plain}\\memory\\long folder name\\secret.txt::$DATA")];
            for host in ["localhost", "127.0.0.1"] {
                others.push(format!("\\\\{host}\\{}\\memory\\long folder name\\secret.txt", plain.replacen(':', "$", 1)));
            }
            others.push(format!("\\\\?\\GLOBALROOT\\DosDevices\\{plain}\\memory\\long folder name\\secret.txt"));
            for other in others {
                match std::fs::read(&other) {
                    Ok(_) => names.push(other.into()),
                    Err(error) => println!(":: not a name here: {other}: {error}"),
                }
            }
        }
        #[cfg(target_os = "linux")]
        names.extend([format!("/proc/self/root{}", text(&home.join("memory/long folder name/secret.txt"))).into(), "/proc/self/environ".into()]);
        for name in &names {
            println!(":: {}", name.display());
            assert_eq!(w.no(&all, "fs.read", json!({ "path": text(name) })).await?, "forbidden", "{}", name.display());
            assert_eq!(ingest(&w, &all, &text(name)).await?.0, 403, "{}", name.display());
        }
        assert_eq!(w.no(&all, "fs.write", json!({ "path": text(&link.join("new.txt")), "text": "x" })).await?, "forbidden");
        assert_eq!(w.no(&all, "projects.link", json!({ "path": text(&link) })).await?, "forbidden");
        // The link itself is a file of the workspace
        w.ok(&all, "fs.delete", json!({ "path": text(&link) })).await?;
        assert!(home.join("memory/long folder name/secret.txt").is_file());

        // A SQLite store of the owner, where the workspace is open
        let database = home.join("workspace/chats.db");
        w.ok(OWNER, "storage.set_store", json!({ "name": "local-db", "kind": "sql", "url": format!("sqlite://{}", text(&database).trim_start_matches(r"\\?\").replace('\\', "/")) })).await?;
        put(&database, "chats")?;
        for file in ["chats.db", "chats.db-wal"] {
            assert_eq!(w.no(&all, "fs.write", json!({ "path": text(&home.join("workspace").join(file)), "text": "x" })).await?, "forbidden", "{file}");
        }
        assert_eq!(w.no(&all, "fs.read", json!({ "path": text(&database) })).await?, "forbidden");
        std::fs::remove_dir_all(&elsewhere)?;
        Ok(())
    })
}

/// A key's own chats, their attachments, tools and reports work by their methods; another's do not
#[test]
fn a_key_keeps_its_own_chats() -> Result<()> {
    isolated("a_key_keeps_its_own_chats", |w| async move {
        let owners = w.chat(OWNER, None).await?;
        let own = w.chat("ann", None).await?;
        let blob = w.ok("ann", "sessions.put_blob", json!({ "session_id": own, "base64": "aGVsbG8=" })).await?["ref"].clone();
        assert_eq!(w.ok("ann", "sessions.get_blob", json!({ "session_id": own, "ref": blob })).await?["base64"], "aGVsbG8=");
        w.ok("ann", "sessions.files", json!({})).await?;
        assert_eq!(ingest(&w, "ann", "data:text/plain;base64,aGVsbG8=").await?.0, 200);
        let methods = [("context.reports", json!({})), ("context.report", json!({ "request_id": "r" })), ("context.preview", json!({ "request": { "messages": [{ "role": "user", "content": "Hi" }] } })),
            ("chat.tools", json!({})), ("chat.telemetry", json!({})), ("chat.set_tools", json!({ "tools": [] }))];
        for (method, params) in methods {
            let with = |chat: &str| { let mut params = params.clone(); params["chat_id"] = json!(chat); params };
            for (who, chat) in [("ann", &owners), ("bob", &own)] {
                assert_eq!(w.no(who, method, with(chat)).await?, "session_not_found", "{method}");
            }
            // A chat that keeps nothing has only an id of its client
            for chat in [own.as_str(), "temporary-1"] {
                let reply = w.reply("ann", method, with(chat)).await?;
                assert_ne!(reply["error"]["data"]["type"], "session_not_found", "{method}: {reply}");
            }
        }
        assert_eq!(w.no("ann", "kv.delete", json!({ "session_id": owners })).await?, "session_not_found");
        w.ok("ann", "kv.delete", json!({ "session_id": own })).await?;
        assert_eq!(w.ok("ann", "kv.status", json!({})).await?["sessions"], json!([]));
        Ok(())
    })
}

/// What later runs with the owner's permissions is changed only by methods that ask the owner
#[test]
fn a_key_plants_nothing_that_runs_as_the_owner() -> Result<()> {
    isolated("a_key_plants_nothing_that_runs_as_the_owner", |w| async move {
        let all = key(&w, "all", &EVERY).await?;
        let agents = w.home.join("workspace/.agents");
        let at = |name: &str| text(&w.home.join("workspace").join(name));
        put(&agents.join("automations/news.yaml"), "name: news")?;
        put(&agents.join("project.json"), "{}")?;
        put(&w.home.join("workspace/other/automations/news.yaml"), "name: planted")?;
        for name in [".agents/automations/news.yaml", ".agents/automations/new.yaml", ".agents/automations", ".agents/project.json", ".AGENTS/Automations/news.yaml", "other/../.agents/automations/news.yaml"] {
            assert_eq!(w.no(&all, "fs.write", json!({ "path": at(name), "text": "x" })).await?, "forbidden", "{name}");
            assert_eq!(w.no(&all, "fs.copy", json!({ "from": at("other"), "to": at(name) })).await?, "forbidden", "{name}");
        }
        for (from, to) in [(".agents", "aside"), ("other", "third/.agents"), ("other/automations", ".agents/automations"), (".agents/automations/news.yaml", "news.yaml")] {
            assert_eq!(w.no(&all, "fs.rename", json!({ "from": at(from), "to": at(to) })).await?, "forbidden", "{from} to {to}");
        }
        for (from, to) in [(".agents", "aside"), ("other", ".agents")] {
            assert_eq!(w.no(&all, "fs.copy", json!({ "from": at(from), "to": at(to) })).await?, "forbidden", "{from} to {to}");
        }
        assert_eq!(std::fs::read_to_string(agents.join("automations/news.yaml"))?, "name: news");
        // Read, and the text that agents work by, stay open
        assert_eq!(w.ok(&all, "fs.read", json!({ "path": at(".agents/automations/news.yaml") })).await?["text"], "name: news");
        w.ok(&all, "fs.write", json!({ "path": at(".agents/rules/style.md"), "text": "Short lines" })).await?;
        w.ok(&all, "fs.rename", json!({ "from": at("other"), "to": at("renamed") })).await?;
        w.ok(OWNER, "fs.write", json!({ "path": at(".agents/automations/new.yaml"), "text": "name: new" })).await?;
        // What a tool is, what it may do and whether it asks first
        assert_eq!(w.no(&all, "tools.write_file", json!({ "kind": "skill", "name": "note", "text": "x" })).await?, "forbidden");
        for patch in [json!({ "security_mode": "always_allow" }), json!({ "execution_mode": "auto" }), json!({ "trust_annotations": true }), json!({ "permissions": { "network": true } })] {
            assert_eq!(w.no(&all, "tools.set_settings", json!({ "kind": "skill", "name": "note", "patch": patch })).await?, "forbidden");
        }
        // Where the backups go is the owner's choice too
        assert_eq!(w.no(&all, "config.set", json!({ "section": "ops", "patch": { "backup_dir": at("b") } })).await?, "forbidden");
        w.ok(&all, "config.set", json!({ "section": "ops", "patch": { "metrics_enabled": true } })).await?;
        Ok(())
    })
}

/// The artifacts lie in the workspace, and not even the owner reaches them as files
#[test]
fn no_file_method_opens_the_artifacts() -> Result<()> {
    isolated("no_file_method_opens_the_artifacts", |w| async move {
        let workspace = w.home.join("workspace");
        put(&workspace.join("notes.md"), "open")?;
        let chat = w.chat(OWNER, None).await?;
        let made = w.ok(OWNER, "artifacts.save", json!({ "session_id": chat, "key": "m1:0", "title": "Shop", "type": "page", "extension": "html", "text": "<html>" })).await?;
        let shown = w.ok(OWNER, "artifacts.get", json!({ "id": made["artifact"]["id"] })).await?;
        let file = std::path::PathBuf::from(shown["path"].as_str().context("path")?);
        assert!(file.is_file());
        let all = key(&w, "all", &EVERY).await?;
        for who in [OWNER, &all] {
            for path in [&file, file.parent().context("item")?, &workspace.join(".artifact")] {
                refused(&w, who, path).await?;
            }
            // A new file in it, and the whole folder with it inside
            assert_eq!(w.no(who, "fs.write", json!({ "path": text(&workspace.join(".artifact/new/a.txt")), "text": "x" })).await?, "forbidden");
            for method in ["fs.copy", "fs.rename"] {
                assert_eq!(w.no(who, method, json!({ "from": text(&workspace), "to": text(&w.home.join("models/taken")) })).await?, "forbidden", "{method}");
            }
            assert_eq!(w.no(who, "fs.delete", json!({ "path": text(&workspace) })).await?, "forbidden");
            // The workspace itself is opened and listed as before, without a word of what is left out
            w.ok(who, "workspace.set", json!({ "path": text(&workspace) })).await?;
            for recursive in [false, true] {
                let listed = w.ok(who, "fs.list", json!({ "path": text(&workspace), "recursive": recursive })).await?;
                let names: Vec<_> = listed["items"].as_array().context("items")?.iter().filter_map(|item| item["path"].as_str()).collect();
                assert!(names.contains(&"notes.md") && !listed.to_string().contains("rtifact") && !listed.to_string().contains("Shop"), "{listed}");
                assert_eq!((&listed["truncated"], &listed["skipped"]), (&json!(false), &json!(0)));
            }
        }
        assert_eq!(w.ok(OWNER, "artifacts.get", json!({ "id": made["artifact"]["id"] })).await?["text"], "<html>");
        // Nor does a command that works in the workspace, where the system can confine it
        let policy = cluaiz_agents::execution::os_sandbox::SandboxPolicy::for_agent(&workspace);
        assert!(policy.hidden.contains(&workspace.join(".artifact")), "{:?}", policy.hidden);
        Ok(())
    })
}
