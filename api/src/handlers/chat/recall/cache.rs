//! Build and cache the searchable map for each chat.
use super::*;
use super::log::messages;
use std::sync::{Arc, LazyLock, Mutex};

static MAPS: LazyLock<Mutex<Vec<(String, Arc<ChatMap>)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// The chat's Chat Map, rebuilt when its log has grown
pub fn chat_map(chat: &str) -> Option<Arc<ChatMap>> {
    let log = match cluaiz_agents::memory::store_for(chat).read_shared(chat) {
        Ok(log) => log,
        Err(e) => {
            tracing::warn!("⚠️ [Memory] Could not read chat {}: {}", chat, e);
            return None;
        }
    };
    // The kept map when the log has not grown (checked before anything is built)
    let version = log.events.last().map_or(0, |e| e.seq);
    {
        let mut maps = MAPS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = maps.iter().position(|(id, map)| id == chat && map.version == version) {
            let hit = maps.remove(at);
            maps.push(hit.clone());
            return Some(hit.1);
        }
    }
    let (version, messages, updates, summaries, steps) = messages(chat, &log);
    // Let go of the shared log before the long part, so an append meanwhile does not copy it
    drop(log);
    let map = Arc::new(build_map(chat, version, messages, updates, summaries, steps));
    let mut maps = MAPS.lock().unwrap_or_else(|e| e.into_inner());
    maps.retain(|(id, _)| id != chat);
    maps.push((chat.to_string(), map.clone()));
    if maps.len() > HOT_CHATS {
        maps.remove(0);
    }
    Some(map)
}

/// Chats whose Chat Map is being built again in the background
static REBUILDING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Events a kept Chat Map may be behind before a chat request asks for a new build (the request's
/// own message; the end of each turn builds it again anyway)
const HOT_MAP_SLACK: u64 = 8;

/// The chat's Chat Map for a chat request: the last one built, also when the log has grown since
/// (what was added since is the newest part of the chat, which the prompt shows); a map further
/// behind is built again in the background. Only a chat with no map yet is built here. At 20k
/// messages a build takes about 300 ms, more than the whole budget of a request's preparation.
pub fn chat_map_hot(chat: &str) -> Option<Arc<ChatMap>> {
    let kept = MAPS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(id, _)| id == chat).map(|(_, map)| Arc::clone(map));
    let Some(map) = kept else { return chat_map(chat) };
    let newest = cluaiz_agents::memory::store_for(chat).read_shared(chat).ok().and_then(|log| log.events.last().map(|e| e.seq)).unwrap_or(0);
    if newest > map.version + HOT_MAP_SLACK {
        refresh_later(chat);
    }
    Some(map)
}

/// Builds the chat's Chat Map again in the background when its log has grown (one build at a time
/// per chat)
pub fn refresh_later(chat: &str) {
    if !REBUILDING.lock().unwrap_or_else(|e| e.into_inner()).insert(chat.to_string()) {
        return;
    }
    let chat = chat.to_string();
    std::thread::spawn(move || {
        let _ = chat_map(&chat);
        REBUILDING.lock().unwrap_or_else(|e| e.into_inner()).remove(&chat);
    });
}

/// A chat's Chat Map without keeping it in RAM (searches over other chats)
pub(super) fn chat_map_uncached(chat: &str) -> Option<ChatMap> {
    let log = cluaiz_agents::memory::store_for(chat).read(chat).ok()?;
    let (version, messages, updates, summaries, steps) = messages(chat, &log);
    Some(build_map(chat, version, messages, updates, summaries, steps))
}

pub(super) fn build_map(
    chat: &str,
    version: u64,
    messages: Vec<MessageIn>,
    updates: Vec<TaskUpdate>,
    summaries: std::collections::HashMap<String, EpisodeSummary>,
    steps: Steps,
) -> ChatMap {
    let started = std::time::Instant::now();
    let cards = build_cards(&messages);
    let index = CardIndex::build(&cards);
    let texts: Vec<String> = messages.into_iter().map(|m| m.text).collect();
    let episodes = episodes(&cards, &texts.iter().map(String::as_str).collect::<Vec<_>>(), EpisodeRules::default());
    let mut episodes = episodes;
    for episode in &mut episodes {
        episode.summary = summaries.get(&episode.id).cloned();
    }
    let user_text = |pos: u64| cards.iter().position(|c| c.pos == pos && c.role == "user").map(|i| texts[i].clone());
    let tasks = tasks(&cards, &episodes, &updates, &user_text);
    let map = ChatMap { version, cards, index, texts, episodes, tasks, steps };
    tracing::info!("🗺️ [Memory] Chat map of {} built: {} cards in {} ms", chat, map.cards.len(), started.elapsed().as_millis());
    map
}

/// Drops the chat's Chat Map from RAM (its history was deleted)
pub fn forget(chat: &str) {
    MAPS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(id, _)| id != chat);
}

