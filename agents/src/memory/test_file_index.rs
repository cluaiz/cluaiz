use super::*;
use crate::memory::{app_messages, backends::config::{self, StorageConfig}, memory_root, store_for, HeaderChange, JsonlStore, NewEvent, SessionFilter};
use serde_json::json;

const LONG: Duration = Duration::from_secs(600);

fn sent(id: &str, names: &[&str]) -> NewEvent {
    let files: Vec<Value> = names.iter().map(|name| json!({ "name": name, "type": "text/plain", "size": 3, "previewUrl": "data:text/plain;base64,c2VjcmV0" })).collect();
    NewEvent::new(app_messages::KIND, json!({ "msg_id": id, "message": { "id": id, "sender": "user", "text": "", "date": 1766657702000i64, "attachments": files } }))
}

fn chats() -> Vec<SessionHeader> {
    crate::memory::all_sessions_matching(&SessionFilter::default())
}

fn names(chat: &str) -> Vec<String> {
    let (lists, building) = of(&chats(), LONG);
    assert!(!building);
    lists.iter().filter(|(id, _)| id == chat).flat_map(|(_, list)| list.files.iter().map(|f| f.name.clone())).collect()
}

fn on_disk() -> usize {
    std::fs::read_dir(folder()).into_iter().flatten().count()
}

/// A chat on plain files, or in a database that other Engines share
fn in_both_stores(test: &str, check: impl Fn(&str, &dyn EventStore) -> Result<()>) -> Result<()> {
    if !super::super::test_home::run(&format!("memory::file_index::tests::{test}"))? {
        return Ok(());
    }
    std::fs::create_dir_all(memory_root())?;
    let url = format!("sqlite:{}", memory_root().join("shared.db").to_string_lossy().replace('\\', "/"));
    let settings: StorageConfig = serde_json::from_value(json!({ "stores": { "db": { "kind": "sql", "url": url } }, "sessions": { "in_db": { "primary": "db" } } }))?;
    settings.save()?;
    // What another Engine on the same store does: it shares no memory with this one
    check("in_files", &JsonlStore::new(memory_root()))?;
    check("in_db", &*config::named_store("db")?)
}

#[test]
fn an_event_without_its_header_is_seen() -> Result<()> {
    in_both_stores("an_event_without_its_header_is_seen", |chat, _| {
        let store = store_for(chat);
        store.append(chat, vec![sent("m1", &["a.txt"])])?;
        store.sync(chat)?;
        assert_eq!(names(chat), ["a.txt"]);
        // The Engine stops here: the event is in the log, the header still names the one before
        store.append(chat, vec![NewEvent::new(app_messages::DELETED, json!({ "msg_id": "m1" }))])?;
        let header = store.header(chat)?.ok_or_else(|| anyhow::anyhow!("header"))?;
        assert_eq!((header.last_seq, store.last_seq(chat)?), (1, 2), "the header stays behind");
        assert!(names(chat).is_empty());
        Ok(())
    })
}

#[test]
fn what_another_engine_writes_and_deletes_is_seen() -> Result<()> {
    in_both_stores("what_another_engine_writes_and_deletes_is_seen", |chat, other| {
        let store = store_for(chat);
        store.append(chat, vec![sent("m1", &["a.txt"])])?;
        store.sync(chat)?;
        assert_eq!(names(chat), ["a.txt"]);
        other.append(chat, vec![sent("m1", &["b.txt"]), sent("m2", &["c.txt"])])?;
        other.sync(chat)?;
        assert_eq!(names(chat), ["b.txt", "c.txt"]);
        let before = on_disk();
        other.delete_session(chat)?;
        let left = chats();
        keep_only(&left);
        assert!(!left.iter().any(|h| h.id == chat) && names(chat).is_empty());
        assert_eq!(on_disk(), before - 1);
        assert!(!kept().contains_key(chat));
        Ok(())
    })
}

#[test]
fn a_damaged_or_removed_list_is_made_again() -> Result<()> {
    in_both_stores("a_damaged_or_removed_list_is_made_again", |chat, _| {
        let store = store_for(chat);
        store.append(chat, vec![sent("m1", &["a.txt"])])?;
        store.sync(chat)?;
        assert_eq!(names(chat), ["a.txt"]);
        let path = folder().join(file_name(chat));
        let whole = std::fs::read_to_string(&path)?;
        // The hash of the content is kept, not the content
        assert!(whole.contains("a.txt") && !whole.contains("data:") && !whole.contains("c2VjcmV0"), "{whole}");
        for damaged in ["", &whole[..whole.len() / 2], "[]", "{\"last_seq\":1,\"files\":[{}]}", "{\"last_seq\":99,\"files\":[]}", "{\"format\":1,\"last_seq\":1,\"files\":[]}"] {
            std::fs::write(&path, damaged)?;
            kept().clear();
            assert_eq!(names(chat), ["a.txt"], "{damaged}");
            assert_eq!(std::fs::read_to_string(&path)?, whole);
        }
        std::fs::remove_dir_all(folder())?;
        kept().clear();
        assert_eq!(names(chat), ["a.txt"]);
        forget(chat);
        assert!(!path.exists());
        store.delete_session(chat)?;
        Ok(())
    })
}

#[test]
fn a_call_ends_with_what_there_is_and_the_next_one_goes_on() -> Result<()> {
    if !super::super::test_home::run("memory::file_index::tests::a_call_ends_with_what_there_is_and_the_next_one_goes_on")? {
        return Ok(());
    }
    for chat in ["c1", "c2", "c3"] {
        store_for(chat).append(chat, vec![sent("m", &[chat])])?;
        store_for(chat).set_header(chat, HeaderChange::default())?;
    }
    let step = || {
        let (lists, building) = of(&chats(), Duration::ZERO);
        (lists.len(), building)
    };
    assert_eq!([step(), step(), step(), step()], [(1, true), (2, true), (3, false), (3, false)]);
    // A changed chat goes first, and its old list is not shown while it waits
    for chat in ["c1", "c2"] {
        store_for(chat).append(chat, vec![sent("n", &["new"])])?;
        store_for(chat).sync(chat)?;
    }
    assert_eq!([step(), step()], [(2, true), (3, false)]);
    let (lists, _) = of(&chats(), Duration::ZERO);
    assert_eq!(lists.iter().map(|(_, list)| list.files.len()).sum::<usize>(), 5);
    Ok(())
}
