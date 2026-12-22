//! Rebuild searchable messages from the session event log.
use super::*;
use cluaiz_agents::memory::transcript::transcript;
use cluaiz_context::memory::Enrichment;

/// Messages of the chat for the card builder: the visible transcript, with the tools and files
/// of each answer's tool steps
type Logged = (u64, Vec<MessageIn>, Vec<TaskUpdate>, std::collections::HashMap<String, EpisodeSummary>, Steps);

pub(super) fn messages(chat: &str, log: &cluaiz_agents::memory::ReadLog) -> Logged {
    let store = cluaiz_agents::memory::store_for(chat);
    let slots = transcript(&super::super::ingest_events::with_blob_texts(store.as_ref(), chat, &log.events));
    let mut tools: std::collections::HashMap<u64, (Vec<String>, Vec<String>)> = Default::default();
    // Tool steps are logged just before the answer message they belong to
    let mut pending: (Vec<String>, Vec<String>) = Default::default();
    let mut steps: Steps = Default::default();
    let mut pending_steps: Vec<(String, String)> = Vec::new();
    for event in &log.events {
        match event.kind.as_str() {
            "tool_result" => {
                // A large result is kept in a blob
                let result = match event.data.get("result") {
                    Some(Value::String(text)) => text.clone(),
                    Some(Value::Object(blob)) => blob
                        .get("blob")
                        .and_then(Value::as_str)
                        .and_then(|reference| store.get_blob(chat, reference).ok())
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                pending_steps.push((event.str("tool").unwrap_or_default().to_string(), result));
            }
            "tool_call" => {
                if let Some(tool) = event.str("tool") {
                    pending.0.push(tool.to_string());
                }
                match event.data.get("files").and_then(Value::as_array) {
                    Some(files) => pending.1.extend(files.iter().filter_map(Value::as_str).map(str::to_string)),
                    // Imported or older events: the files come from the arguments
                    None => {
                        let args = event.data.get("args").cloned().or_else(|| {
                            cluaiz_agents::memory::records::call_json(event.str("call").unwrap_or_default())
                                .and_then(|c| c.get("arguments").cloned())
                        });
                        pending.1.extend(args.map(|a| cluaiz_agents::memory::records::files_touched(&a)).unwrap_or_default());
                    }
                }
            }
            "turn.interrupted" => {
                let work = std::mem::take(&mut pending);
                let results = std::mem::take(&mut pending_steps);
                if let Some(pos) = event.data.get("user_pos").and_then(Value::as_u64) {
                    let entry = tools.entry(pos).or_default();
                    entry.0.extend(work.0);
                    entry.1.extend(work.1);
                    let saved = steps.entry(pos).or_default();
                    for result in results {
                        if !saved.contains(&result) {
                            saved.push(result);
                        }
                    }
                }
            }
            "message.edited" | "message.retracted" => {
                if let Some(pos) = event.data.get("pos").and_then(Value::as_u64) {
                    tools.remove(&pos);
                    steps.remove(&pos);
                }
            }
            "message" if event.str("source") == Some("engine") => {
                if let Some(pos) = event.data.get("pos").and_then(Value::as_u64) {
                    tools.insert(pos, std::mem::take(&mut pending));
                    steps.insert(pos, std::mem::take(&mut pending_steps));
                }
            }
            _ => {}
        }
    }
    let times: std::collections::HashMap<&str, &str> = log.events.iter().map(|e| (e.id.as_str(), e.ts.as_str())).collect();
    // Idle-time cards: the newest one for a turn wins; it describes the question and the answer
    let mut enriched: std::collections::HashMap<u64, Enrichment> = Default::default();
    for event in log.events.iter().filter(|e| e.kind == "card_enrichment") {
        let Ok(enrichment) = serde_json::from_value::<Enrichment>(Value::Object(event.data.clone())) else { continue };
        for key in ["user_pos", "answer_pos"] {
            if let Some(pos) = event.data.get(key).and_then(Value::as_u64) {
                enriched.insert(pos, enrichment.clone());
            }
        }
    }
    let messages = slots
        .into_iter()
        .map(|(pos, logged)| {
            let (tools, files) = tools.remove(&pos).unwrap_or_default();
            let tool_text: String = steps
                .get(&pos)
                .map(|s| s.iter().map(|(_, result)| result.as_str()).collect::<Vec<_>>().join("\n"))
                .unwrap_or_default()
                .chars()
                .take(MAX_TOOL_TEXT_CHARS)
                .collect();
            MessageIn {
                tool_text,
                ts: times.get(logged.event_id.as_str()).copied().unwrap_or_default().to_string(),
                id: logged.event_id,
                pos,
                role: logged.role,
                text: logged.text,
                tools,
                files,
                enrichment: enriched.remove(&pos),
            }
        })
        .collect();
    let updates = log
        .events
        .iter()
        .filter(|e| e.kind == "task")
        .filter_map(|e| serde_json::from_value::<TaskUpdate>(Value::Object(e.data.clone())).ok())
        .collect();
    let summaries = log
        .events
        .iter()
        .filter(|e| e.kind == "episode_summary")
        .filter_map(|e| Some((e.str("episode")?.to_string(), serde_json::from_value::<EpisodeSummary>(Value::Object(e.data.clone())).ok()?)))
        .collect();
    (log.events.last().map_or(0, |e| e.seq), messages, updates, summaries, steps)
}

