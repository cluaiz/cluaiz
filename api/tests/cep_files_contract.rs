//! `sessions.files` through the real router, each test in a process with a Cluaiz home of its own.
#[path = "support/home.rs"]
mod home;

use anyhow::{Context, Result};
use cluaiz_agents::memory::{store_for, NewEvent};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};
use std::time::Instant;

impl World {
    async fn send(&self, who: &str, chat: &str, id: &str, date: i64, files: Value) -> Result<Value> {
        self.ok(who, "sessions.put_messages", json!({ "session_id": chat, "messages": [{ "id": id, "sender": "user", "text": "Look", "date": date, "attachments": files }] })).await
    }

    async fn files(&self, who: &str, params: Value) -> Result<Value> {
        let answer = self.ok(who, "sessions.files", params).await?;
        anyhow::ensure!(answer["building"] == false, "{answer}");
        Ok(answer)
    }

    async fn names(&self, who: &str, params: Value) -> Result<Vec<String>> {
        let answer = self.files(who, params).await?;
        Ok(answer["files"].as_array().context("files")?.iter().map(|f| f["name"].as_str().unwrap_or_default().to_string()).collect())
    }
}

fn file(name: &str) -> Value {
    json!({ "name": name, "type": "text/plain", "size": 3 })
}

#[test]
fn files_follow_their_messages_and_never_hold_content() -> Result<()> {
    isolated("files_follow_their_messages_and_never_hold_content", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let blob = w.ok(OWNER, "sessions.put_blob", json!({ "session_id": chat, "base64": "aGVsbG8=" })).await?["ref"].clone();
        w.send(OWNER, &chat, "m1", 1_000_000, json!([
            { "name": "photo.png", "type": "image/png", "size": 9, "previewUrl": "data:image/png;base64,c2VjcmV0" },
            { "name": "kept.pdf", "type": "application/pdf", "size": 5, "previewUrl": blob },
            { "name": "web.txt", "type": "text/plain", "size": 2, "previewUrl": "https://example.com/web.txt?token=c2VjcmV0#x" },
            { "name": "x".repeat(5000), "type": "data:text/plain;base64,c2VjcmV0", "size": 1, "pastedContent": "c2VjcmV0" },
        ])).await?;
        w.ok(OWNER, "sessions.put_messages", json!({ "session_id": chat, "messages": [{ "id": "m2", "sender": "assistant", "text": "", "attachments": [file("made.txt")] }] })).await?;
        let answer = w.files(OWNER, json!({})).await?;
        let find = |name: &str| answer["files"].as_array().into_iter().flatten().find(|f| f["name"] == name).cloned().unwrap_or_default();
        assert_eq!(answer["total"], 4, "{answer}");
        assert_eq!(find("photo.png"), json!({ "session_id": chat, "message_id": "m1", "name": "photo.png", "type": "image/png", "size": 9, "ref": "sha256:2bb80d537b1da3e38bd30361aa855686bde0eacd7162fef6a25fe97bf527a25b", "date": "1970-01-01T00:16:40.000Z" }));
        assert_eq!((&find("kept.pdf")["ref"], &find("web.txt")["url"]), (&blob, &json!("https://example.com/web.txt")));
        let mut kept = String::new();
        for entry in std::fs::read_dir(w.home.join("memory/file_index"))? {
            kept.push_str(&std::fs::read_to_string(entry?.path())?);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let rights = |path: std::path::PathBuf| anyhow::Ok(std::fs::metadata(path)?.permissions().mode());
            let list = std::fs::read_dir(w.home.join("memory/file_index"))?.next().context("list")??.path();
            assert_eq!(rights(list)?, rights(w.home.join("memory/sessions").join(&chat).join("events.jsonl"))?);
        }
        assert!(kept.contains("photo.png") && !kept.contains("c2VjcmV0") && kept.len() < 2000, "{kept}");
        assert_eq!(w.names(OWNER, json!({ "type": "image/" })).await?, ["photo.png"]);
        assert_eq!(w.names(OWNER, json!({ "query": "KEPT" })).await?, ["kept.pdf"]);
        assert_eq!(w.no(OWNER, "sessions.files", json!({ "name": "kept" })).await?, "invalid_params");
        // Edited, then deleted
        w.send(OWNER, &chat, "m1", 1_000_000, json!([file("other.txt")])).await?;
        assert_eq!(w.names(OWNER, json!({})).await?, ["other.txt"]);
        w.ok(OWNER, "sessions.put_messages", json!({ "session_id": chat, "messages": [], "replace": true })).await?;
        assert!(w.names(OWNER, json!({})).await?.is_empty());
        // A chat of an API client, without records of the App: its log holds the attachments
        let native = w.chat(OWNER, None).await?;
        let said = |text: &str, name: &str| json!({ "pos": 0, "role": "user", "text": text, "attachments": [file(name)] });
        store_for(&native).append(&native, vec![NewEvent::new("message", said("One", "first.txt"))])?;
        assert_eq!(w.names(OWNER, json!({})).await?, ["first.txt"]);
        store_for(&native).append(&native, vec![NewEvent::new("message.edited", said("Two", "second.txt"))])?;
        assert_eq!(w.names(OWNER, json!({})).await?, ["second.txt"]);
        store_for(&native).append(&native, vec![NewEvent::new("message.retracted", json!({ "pos": 0 }))])?;
        assert!(w.names(OWNER, json!({})).await?.is_empty());
        Ok(())
    })
}

fn blobs(w: &World, chat: &str) -> usize {
    std::fs::read_dir(w.home.join("memory/sessions").join(chat).join("blobs")).into_iter().flatten().count()
}

/// The App keeps a sent file inside its message, as a data URL
#[test]
fn a_file_inside_its_message_opens_by_its_reference() -> Result<()> {
    isolated("a_file_inside_its_message_opens_by_its_reference", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let message = json!({ "id": "m1", "sender": "user", "text": "Look", "date": 1000, "attachments": [
            { "name": "photo.png", "type": "image/png", "size": 6, "previewUrl": "data:image/png;base64,c2VjcmV0" },
            { "name": "note.txt", "type": "text/plain", "size": 5, "previewUrl": "data:text/plain,a%20%2B+b" },
            { "name": "call.wav", "type": "audio/wav", "size": 5 },
            { "name": "clip.mp4", "type": "video/mp4", "size": 99, "previewUrl": "blob:http://localhost/1" },
            { "name": "broken.png", "type": "image/png", "size": 6, "previewUrl": "data:image/png;base64,%%%" },
        ], "parts": [
            { "type": "image_url", "image_url": { "url": "data:image/png;base64,c2VjcmV0" } },
            { "type": "audio_url", "audio_url": { "url": "data:audio/wav;base64,aGVsbG8=" } },
            { "type": "video_url", "video_url": { "url": "data:video/mp4;base64,aGVsbG8=" } },
        ] });
        w.ok(OWNER, "sessions.put_messages", json!({ "session_id": chat, "messages": [message] })).await?;
        let log = w.home.join("memory/sessions").join(&chat).join("events.jsonl");
        let written = std::fs::read(&log)?;
        let answer = w.files(OWNER, json!({})).await?;
        let reference = |name: &str| answer["files"].as_array().into_iter().flatten().find(|f| f["name"] == name).map(|f| f["ref"].clone()).unwrap_or_default();
        assert_eq!(answer["total"], 5, "{answer}");
        // A part of another size, and a data URL that is none, are not passed off as the file
        assert_eq!((reference("clip.mp4"), reference("broken.png")), (Value::Null, Value::Null));
        assert_eq!(blobs(&w, &chat), 0, "a list writes no content");
        for (name, content) in [("photo.png", "c2VjcmV0"), ("note.txt", "YSArK2I="), ("call.wav", "aGVsbG8=")] {
            let blob = w.ok(OWNER, "sessions.get_blob", json!({ "session_id": chat, "ref": reference(name) })).await?;
            assert_eq!(blob["base64"], content, "{name}");
        }
        assert_eq!(blobs(&w, &chat), 3, "read out once, for all files of the chat");
        // The message is as it was, in the log and for an App that reads it back
        assert_eq!(std::fs::read(&log)?, written);
        assert_eq!(w.ok(OWNER, "sessions.messages", json!({ "session_id": chat })).await?["messages"], json!([message]));

        // The reference opens nothing in the chat of another, nor another's chat
        let hers = w.chat("ann", None).await?;
        for (who, at) in [("ann", &hers), ("ann", &chat), ("bob", &chat), (OWNER, &w.chat(OWNER, None).await?)] {
            let error = w.no(who, "sessions.get_blob", json!({ "session_id": at, "ref": reference("photo.png") })).await?;
            assert_eq!(error, if at == &chat { "session_not_found" } else { "blob_not_found" });
        }
        // The same picture in two messages and in a branch: taking one away leaves the others
        let picture = json!([{ "name": "again.png", "type": "image/png", "size": 6, "previewUrl": "data:image/png;base64,c2VjcmV0" }]);
        w.send(OWNER, &chat, "m2", 2000, picture.clone()).await?;
        let branch = w.chat(OWNER, None).await?;
        w.send(OWNER, &branch, "m1", 3000, picture).await?;
        w.ok(OWNER, "sessions.put_messages", json!({ "session_id": chat, "messages": [{ "id": "m2", "sender": "user", "text": "Look", "date": 2000, "attachments": [] }] })).await?;
        for at in [&chat, &branch] {
            assert_eq!(w.ok(OWNER, "sessions.get_blob", json!({ "session_id": at, "ref": reference("photo.png") })).await?["base64"], "c2VjcmV0");
        }
        w.ok(OWNER, "sessions.delete", json!({ "session_id": chat })).await?;
        assert!(!w.home.join("memory/sessions").join(&chat).exists());
        assert_eq!(w.ok(OWNER, "sessions.get_blob", json!({ "session_id": branch, "ref": reference("photo.png") })).await?["base64"], "c2VjcmV0");
        Ok(())
    })
}

#[test]
fn a_caller_learns_nothing_of_the_chats_of_others() -> Result<()> {
    isolated("a_caller_learns_nothing_of_the_chats_of_others", |w| async move {
        let (own, hers) = (w.chat(OWNER, None).await?, w.chat("ann", None).await?);
        w.send(OWNER, &own, "m1", 1000, json!([file("owner secret.txt")])).await?;
        w.send("ann", &hers, "m1", 2000, json!([file("ann secret.txt")])).await?;
        // The owner's list is in RAM now; that opens it to nobody
        assert_eq!(w.names(OWNER, json!({})).await?, ["owner secret.txt"]);
        for query in [json!({}), json!({ "query": "secret" }), json!({ "query": "owner" }), json!({ "type": "text/" })] {
            assert_eq!(w.files("bob", query).await?, json!({ "files": [], "total": 0, "next": null, "building": false }));
        }
        assert_eq!((w.names("ann", json!({})).await?, w.files("ann", json!({ "query": "secret" })).await?["total"].as_u64()), (vec!["ann secret.txt".to_string()], Some(1)));
        // Shared, then not any more
        w.ok(OWNER, "sessions.set_header", json!({ "session_id": own, "share": "members", "members": ["u_token_bob"] })).await?;
        assert_eq!(w.names("bob", json!({})).await?, ["owner secret.txt"]);
        w.ok(OWNER, "sessions.set_header", json!({ "session_id": own, "share": "owner" })).await?;
        assert!(w.names("bob", json!({})).await?.is_empty());
        // A chat the Engine does not store, and a deleted one, leave nothing behind
        let external = json!({ "session_id": "c-external", "events": [{ "id": "e1", "session": "c-external", "seq": 1, "ts": "2026-12-25T10:00:00.000Z", "kind": "message", "data": { "pos": 0, "role": "user", "text": "x", "attachments": [file("external.txt")] } }] });
        w.reply(OWNER, "sessions.import", external).await?;
        assert_eq!(w.names(OWNER, json!({})).await?, ["owner secret.txt"]);
        w.ok(OWNER, "sessions.delete", json!({ "session_id": own })).await?;
        w.ok("ann", "sessions.delete", json!({ "session_id": hers })).await?;
        assert_eq!(std::fs::read_dir(w.home.join("memory/file_index"))?.count(), 0);
        Ok(())
    })
}

#[test]
fn pages_stay_in_order_while_files_arrive() -> Result<()> {
    isolated("pages_stay_in_order_while_files_arrive", |w| async move {
        let chats = [w.chat(OWNER, None).await?, w.chat(OWNER, None).await?];
        for n in 0..6 {
            w.send(OWNER, &chats[n % 2], &format!("m{n}"), 1000 * n as i64, json!([file(&format!("{n}a")), file(&format!("{n}b"))])).await?;
        }
        let (mut names, mut after) = (Vec::new(), Value::Null);
        loop {
            let page = w.files(OWNER, json!({ "limit": 5, "after": after })).await?;
            names.extend(page["files"].as_array().context("files")?.iter().map(|f| f["name"].as_str().unwrap_or_default().to_string()));
            // Newer than everything read so far, in a chat that is still being paged
            w.send(OWNER, &chats[0], &format!("late{}", names.len()), 1_000_000, json!([file("late")])).await?;
            after = page["next"].clone();
            if after.is_null() {
                break;
            }
        }
        assert_eq!(names, ["5b", "5a", "4b", "4a", "3b", "3a", "2b", "2a", "1b", "1a", "0b", "0a"]);
        Ok(())
    })
}

/// Many chats of 20 messages, a file in every fourth message
#[test]
#[ignore = "a measurement"]
fn speed_with_many_chats() -> Result<()> {
    let test = "speed_with_many_chats";
    let count: usize = std::env::var("CLUAIZ_ITEMS").ok().and_then(|n| n.parse().ok()).unwrap_or(2000);
    let home = tempfile::tempdir()?;
    // Each step in a new process: nothing in the RAM of the Engine
    for step in ["make", "first", "again"] {
        if std::env::var(home::CHILD).as_deref() == Ok(test) {
            break;
        }
        let reply = home::child(test, home.path())?.env("STEP", step).output()?;
        let text = String::from_utf8_lossy(&reply.stdout);
        text.lines().filter(|line| line.starts_with("::")).for_each(|line| println!("{line}"));
        assert!(reply.status.success(), "{text} {}", String::from_utf8_lossy(&reply.stderr));
    }
    if std::env::var(home::CHILD).as_deref() != Ok(test) {
        return Ok(());
    }
    isolated(test, |w| async move {
        let step = std::env::var("STEP")?;
        if step == "make" {
            for _ in 0..count {
                let chat = w.chat(OWNER, None).await?;
                let messages: Vec<Value> = (0..20).map(|n| json!({ "id": format!("m{n}"), "sender": if n % 2 == 0 { "user" } else { "assistant" }, "text": "word ".repeat(100), "date": n, "attachments": if n % 4 == 0 { json!([file("a.txt")]) } else { json!([]) } })).collect();
                w.ok(OWNER, "sessions.put_messages", json!({ "session_id": chat, "messages": messages })).await?;
            }
            return Ok(());
        }
        let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
        let mut times = Vec::new();
        loop {
            let start = Instant::now();
            let answer = w.ok(OWNER, "sessions.files", json!({})).await?;
            times.push(ms(start));
            if answer["building"] == false {
                assert_eq!(answer["total"], count * 5);
                break;
            }
        }
        println!("::{count} chats, {step}: {} calls until complete, first {:.0} ms, longest {:.0} ms, all {:.0} ms", times.len(), times[0], times.iter().copied().fold(0.0, f64::max), times.iter().sum::<f64>());
        let mut warm = Vec::new();
        for _ in 0..20 {
            let start = Instant::now();
            w.files(OWNER, json!({ "query": "a" })).await?;
            warm.push(ms(start));
        }
        warm.sort_by(f64::total_cmp);
        println!("::{count} chats, {step}: then median {:.1} ms, slowest {:.1} ms", warm[10], warm[19]);
        let ids: Vec<String> = cluaiz_agents::memory::all_sessions(None).into_iter().map(|h| h.id).collect();
        // A store of its own has asked for nothing yet, as after a start
        let store = cluaiz_agents::memory::JsonlStore::new(w.home.join("memory"));
        for label in ["first", "second"] {
            use cluaiz_agents::memory::EventStore;
            let start = Instant::now();
            for id in &ids {
                store.last_seq(id)?;
            }
            println!("::last_seq of {count} chats, {label} time: {:.1} ms", ms(start));
        }
        Ok(())
    })
}

/// A page of pictures of one chat: 100 messages, each with a picture inside it
#[test]
#[ignore = "a measurement"]
fn speed_of_pictures_inside_messages() -> Result<()> {
    isolated("speed_of_pictures_inside_messages", |w| async move {
        use base64::Engine as _;
        let chat = w.chat(OWNER, None).await?;
        for n in 0..100u32 {
            let bytes: Vec<u8> = (0..1_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8 ^ n as u8).collect();
            let picture = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
            let message = json!({ "id": format!("m{n}"), "sender": "user", "text": "", "date": n, "attachments": [{ "name": "p.png", "type": "image/png", "size": 1_000_000, "previewUrl": picture }], "parts": [{ "type": "image_url", "image_url": { "url": picture } }] });
            w.ok(OWNER, "sessions.put_messages", json!({ "session_id": chat, "messages": [message] })).await?;
        }
        let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
        let mut lists = Vec::new();
        let mut files = Value::Null;
        for _ in 0..3 {
            let start = Instant::now();
            files = w.files(OWNER, json!({ "limit": 500 })).await?["files"].clone();
            lists.push(ms(start));
        }
        println!("::list of 100 pictures of 1 MB: first {:.0} ms, then {:.2} ms", lists[0], lists[2]);
        let mut reads = Vec::new();
        for file in files.as_array().context("files")? {
            let start = Instant::now();
            assert_eq!(w.ok(OWNER, "sessions.get_blob", json!({ "session_id": chat, "ref": file["ref"] })).await?["size"], 1_000_000);
            reads.push(ms(start));
        }
        let first = reads.remove(0);
        reads.sort_by(f64::total_cmp);
        println!("::content: first {first:.0} ms, then median {:.1} ms, slowest {:.1} ms", reads[reads.len() / 2], reads[reads.len() - 1]);
        Ok(())
    })
}
