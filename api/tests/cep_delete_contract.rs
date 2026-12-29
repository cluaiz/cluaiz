//! How every call that deletes answers: into the bin or for good, by its `mode` or by the setting, and
//! that a thing put back from the bin is again what it was.
#[path = "support/home.rs"]
mod home;
use anyhow::{Context, Result};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn page(chat: &str, key: &str, text: &str) -> Value {
    json!({ "session_id": chat, "key": key, "title": "Shop", "type": "page", "extension": "html", "text": text })
}

fn file(w: &World, name: &str) -> Result<PathBuf> {
    let path = w.home.join("workspace").join(name);
    std::fs::write(&path, name)?;
    Ok(path)
}

fn skill(w: &World, name: &str) -> Result<PathBuf> {
    let path = w.home.join("tools/skills").join(name);
    std::fs::create_dir_all(&path)?;
    std::fs::write(path.join("SKILL.md"), format!("---\nname: {name}\ndescription: Test\n---\nText\n"))?;
    Ok(path)
}

async fn artifact(w: &World, who: &str) -> Result<(Value, PathBuf)> {
    let chat = w.chat(who, None).await?;
    let id = w.ok(who, "artifacts.save", page(&chat, "m1", "<html>1")).await?["artifact"]["id"].clone();
    w.ok(who, "artifacts.save", page(&chat, "m2", "<html>2")).await?;
    let folder = w.home.join("workspace/.artifact").join(id.as_str().context("id")?);
    Ok((id, folder))
}

async fn written_chat(w: &World, who: &str) -> Result<(String, PathBuf)> {
    let chat = w.chat(who, None).await?;
    let message = json!({ "id": "m1", "sender": "user", "text": "The price is 12", "date": 1000, "attachments": [] });
    w.ok(who, "sessions.put_messages", json!({ "session_id": chat, "messages": [message] })).await?;
    let folder = w.home.join("memory/sessions").join(&chat);
    Ok((chat, folder))
}

/// One thing of each call, made anew: the call, its parameters and where the thing lies
async fn things(w: &World, n: &str) -> Result<Vec<(&'static str, Value, PathBuf)>> {
    let (id, artifact) = artifact(w, OWNER).await?;
    let (chat, chat_folder) = written_chat(w, OWNER).await?;
    let (file, folder) = (file(w, &format!("note-{n}.txt"))?, w.home.join(format!("workspace/folder-{n}")));
    std::fs::create_dir_all(folder.join("inner"))?;
    let name = format!("tool-{n}");
    Ok(vec![
        ("fs.delete", json!({ "path": file }), file),
        ("fs.delete", json!({ "path": folder }), folder),
        ("artifacts.delete", json!({ "id": id }), artifact),
        ("sessions.delete", json!({ "session_id": chat }), chat_folder),
        ("tools.uninstall", json!({ "kind": "skill", "name": name }), skill(w, &name)?),
    ])
}

fn with(mut params: Value, mode: &str) -> Value {
    params["mode"] = json!(mode);
    params
}

#[test]
fn a_wrong_mode_deletes_nothing_and_permanent_leaves_nothing() -> Result<()> {
    isolated("a_wrong_mode_deletes_nothing_and_permanent_leaves_nothing", |w| async move {
        for (method, params, place) in things(&w, "a").await? {
            for mode in ["ask", "Bin", ""] {
                assert_eq!(w.reply(OWNER, method, with(params.clone(), mode)).await?["error"]["code"], -32602, "{method} {mode}");
            }
            assert!(place.exists(), "{method}");
            assert_eq!(w.ok(OWNER, method, with(params, "permanent")).await?["went"], "permanent", "{method}");
            assert!(!place.exists(), "{method}");
        }
        // The setting counts when the call says nothing
        w.ok(OWNER, "config.set", json!({ "section": "delete", "patch": { "mode": "permanent" } })).await?;
        for (method, params, place) in things(&w, "b").await? {
            assert_eq!(w.ok(OWNER, method, params).await?["went"], "permanent", "{method}");
            assert!(!place.exists(), "{method}");
        }
        Ok(())
    })
}

/// The things of another person: nobody but the machine's own user opens its bin
#[test]
fn the_things_of_another_person_never_go_into_the_bin() -> Result<()> {
    isolated("the_things_of_another_person_never_go_into_the_bin", |w| async move {
        let bin = bin(&w)?;
        for mode in [Some("bin"), None] {
            let (id, artifact) = artifact(&w, "ann").await?;
            let (chat, folder) = written_chat(&w, "ann").await?;
            for (method, params, place) in [("artifacts.delete", json!({ "id": id }), artifact), ("sessions.delete", json!({ "session_id": chat }), folder)] {
                match mode {
                    Some(mode) => {
                        assert_eq!(w.no("ann", method, with(params, mode)).await?, "no_bin", "{method}");
                        assert!(place.exists(), "{method}");
                    }
                    None => {
                        assert_eq!(w.ok("ann", method, params).await?["went"], "permanent", "{method}");
                        assert!(!place.exists(), "{method}");
                    }
                }
            }
        }
        assert!(names(&bin.join("files")).is_empty());
        Ok(())
    })
}

/// A file in a project is its owner's, whoever deletes it
#[test]
fn a_file_in_the_project_of_another_person_never_goes_into_the_bin() -> Result<()> {
    isolated("a_file_in_the_project_of_another_person_never_goes_into_the_bin", |w| async move {
        let bin = bin(&w)?;
        let project = w.ok("ann", "projects.create", json!({ "name": "Plan" })).await?;
        let path = PathBuf::from(project["folder"].as_str().context("folder")?).join("price.txt");
        std::fs::write(&path, "12")?;
        assert_eq!(w.no(OWNER, "fs.delete", json!({ "path": path, "mode": "bin" })).await?, "no_bin");
        assert!(path.exists());
        assert_eq!(w.ok(OWNER, "fs.delete", json!({ "path": path })).await?["went"], "permanent");
        assert!(!path.exists() && names(&bin.join("files")).is_empty());
        Ok(())
    })
}

/// The bin of the test's own home (Linux: `XDG_DATA_HOME`)
fn bin(w: &World) -> Result<PathBuf> {
    let bin = w.home.join("data/Trash");
    std::fs::create_dir_all(&bin)?;
    Ok(bin)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().to_string()).collect();
    names.sort();
    names
}

#[cfg(target_os = "linux")]
#[test]
fn what_goes_into_the_bin_can_be_put_back_as_it_was() -> Result<()> {
    isolated("what_goes_into_the_bin_can_be_put_back_as_it_was", |w| async move {
        let bin = bin(&w)?;
        for (n, mode) in [("a", Some("bin")), ("b", None)] {
            for (method, params, place) in things(&w, n).await? {
                let asked = mode.map_or(params.clone(), |mode| with(params.clone(), mode));
                assert_eq!(w.ok(OWNER, method, asked).await?["went"], "bin", "{method}");
                assert!(!place.exists(), "{method}");
                let kept = bin.join("files").join(place.file_name().context("name")?);
                assert!(kept.exists(), "{method}: {:?}", names(&bin.join("files")));
                std::fs::rename(&kept, &place)?;
                match method {
                    "artifacts.delete" => {
                        let list = w.ok(OWNER, "artifacts.list", json!({})).await?;
                        assert!(list["artifacts"].as_array().context("artifacts")?.iter().any(|item| item["id"] == params["id"]), "{list}");
                        for (version, text) in [(1, "<html>1"), (2, "<html>2")] {
                            assert_eq!(w.ok(OWNER, "artifacts.get", json!({ "id": params["id"], "version": version })).await?["text"], text);
                        }
                    }
                    "sessions.delete" => {
                        let list = w.ok(OWNER, "sessions.list", json!({})).await?;
                        assert!(list["sessions"].as_array().context("sessions")?.iter().any(|chat| chat["id"] == params["session_id"]), "{list}");
                        assert!(w.ok(OWNER, "sessions.messages", params).await?.to_string().contains("The price is 12"));
                    }
                    "tools.uninstall" => {
                        // The list looks at the folders again after a short time
                        let (name, mut list) = (params["name"].as_str().context("name")?, String::new());
                        for _ in 0..100 {
                            list = w.ok(OWNER, "tools.list", json!({ "kind": "skill" })).await?.to_string();
                            if list.contains(name) { break; }
                            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        }
                        assert!(list.contains(name), "{list}");
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    })
}

/// A server without a desktop: nobody would ever empty its bin
#[cfg(target_os = "linux")]
#[test]
fn without_a_bin_the_wish_for_one_deletes_nothing() -> Result<()> {
    isolated("without_a_bin_the_wish_for_one_deletes_nothing", |w| async move {
        if ["/usr/share/xsessions", "/usr/share/wayland-sessions"].iter().any(|place| !names(Path::new(place)).is_empty()) {
            return Ok(());
        }
        for (method, params, place) in things(&w, "a").await? {
            let reply = w.reply(OWNER, method, with(params.clone(), "bin")).await?;
            assert_eq!((&reply["error"]["code"], &reply["error"]["data"]["type"]), (&json!(-32005), &json!("no_bin")), "{method}: {reply}");
            assert!(place.exists(), "{method}");
            assert_eq!(w.ok(OWNER, method, params).await?["went"], "permanent", "{method}");
            assert!(!place.exists(), "{method}");
        }
        assert!(!w.home.join("data/Trash").exists());
        Ok(())
    })
}
