use super::cache::build_map;
use super::log::messages;
use crate::handlers::chat::ingest_events::{history_messages, ingest_request, ingest_turn};
use crate::handlers::chat::types::{ExternalMessage, MessageContent};
use cluaiz_agents::memory::{external, EventStore};

#[test]
fn interrupted_tools_stay_with_the_question_until_edited() {
    let chat = &cluaiz_agents::memory::new_session_id();
    external::register_external(chat);
    let store = external::mem_store();
    let user = |text: &str| ExternalMessage {
        role: "user".into(),
        content: MessageContent::Text(text.into()),
        ..Default::default()
    };
    let mut sent = vec![user("hello"), user("find buyers")];
    ingest_request(chat, &sent, "first", Some("u_owner"));
    let step = cluaiz_agents::RecordedStep {
        name: "web-search".into(),
        call_xml: r#"<tool_call>{"name":"web-search","arguments":{}}</tool_call>"#.into(),
        result: "buyer-4817".into(),
    };
    use crate::handlers::chat::context_plan::{render_history, HistoryMode};
    let key = render_history(&sent, None, true, HistoryMode::Recent, 3, None).current_key.unwrap();
    let record = cluaiz_agents::TurnRecord { key, block: String::new(), steps: vec![step] };
    crate::handlers::chat::ingest_events::save_interruption(chat, record, &[], None, 2, "first");
    let mut retry = cluaiz_agents::ChatLedger::get(chat).turns.last().unwrap().as_ref().clone();
    retry.steps[0].result = "buyer-9123".into();
    crate::handlers::chat::ingest_events::save_interruption(chat, retry.clone(), &[], None, 2, "first");
    crate::handlers::chat::ingest_events::save_interruption(chat, retry, &[], None, 2, "first");
    assert_eq!(history_messages(chat).len(), 2, "no fake answer");
    sent.push(user("continue"));
    let ledger = cluaiz_agents::ChatLedger::get(chat);
    // A successful retry with no fresh call must still preserve earlier work.
    let turn = ledger.turns.last().unwrap();
    let previous = crate::handlers::chat::ingest_events::interrupted_steps(chat, &ledger, &turn.key, 2);
    let combined = crate::handlers::chat::ingest_events::combine_steps(previous, vec![]);
    assert_eq!(combined, turn.steps);
    assert_eq!(combined.len(), 2);
    for tool_role in [true, false] {
        let rendered = render_history(&sent, Some(&ledger), tool_role, HistoryMode::Recent, 3, None);
        let texts: Vec<_> = rendered.messages.iter().map(|m| m.content.text_content()).collect();
        assert_eq!(texts[1], "find buyers");
        assert_eq!(texts.iter().filter(|t| t.contains("buyer-4817")).count(), 1);
        assert!(texts[3].contains("buyer-4817"));
        assert!(texts[5].contains("buyer-9123"));
        assert_eq!(texts[6], "continue");
    }
    ingest_request(chat, &sent, "second", Some("u_owner"));
    ingest_turn(chat, &[], &[], None, Some("done"), 3, "second");
    let (version, rows, updates, summaries, steps) = messages(chat, &store.read(chat).unwrap());
    assert_eq!(rows[1].tool_text, "buyer-4817\nbuyer-9123");
    assert!(rows[2].tool_text.is_empty() && rows[3].tool_text.is_empty());
    let map = build_map(chat, version, rows, updates, summaries, steps);
    assert_eq!(map.steps_at(&map.cards[0]), None);
    assert_eq!(map.steps_at(&map.cards[1]), Some(1));
    assert_eq!(map.steps_at(&map.cards[2]), None);
    ingest_request(chat, &[user("hello"), user("changed")], "second", Some("u_owner"));
    let (_, rows, _, _, steps) = messages(chat, &store.read(chat).unwrap());
    assert!(rows[1].tool_text.is_empty() && !steps.contains_key(&1));
    store.delete_session(chat).unwrap();
    external::forget_external(chat);
}

#[test]
fn a_retry_with_another_model_inherits_the_interrupted_work_once() {
    let chat = &cluaiz_agents::memory::new_session_id();
    external::register_external(chat);
    let store = external::mem_store();
    let user = |text: &str| ExternalMessage { role: "user".into(), content: MessageContent::Text(text.into()), ..Default::default() };
    let sent = vec![user("hello"), user("find buyers")];
    ingest_request(chat, &sent, "groq-model", Some("u_owner"));
    // The model wrote its call with spaces; the ledger keeps it redacted and re-serialised
    let step = cluaiz_agents::RecordedStep {
        name: "web-search".into(),
        call_xml: "<tool_call>\n{\"name\": \"web_search\", \"arguments\": {\"query\": \"buyers\", \"api_key\": \"fixture-secret-1234\"}}\n</tool_call>".into(),
        result: "buyer-4817".into(),
    };
    use crate::handlers::chat::context_plan::{render_history, HistoryMode};
    let key = render_history(&sent, None, true, HistoryMode::Recent, 3, None).current_key.unwrap();
    let record = cluaiz_agents::TurnRecord { key: key.clone(), block: String::new(), steps: vec![step.clone()] };
    crate::handlers::chat::ingest_events::save_interruption(chat, record, &[], None, 2, "groq-model");
    // The person retries the same question with another model: the request is logged again
    // first, as preflight does, and must not hide the interrupted work
    ingest_request(chat, &sent, "gemini-model", Some("u_owner"));
    let ledger = cluaiz_agents::ChatLedger::get(chat);
    let previous = crate::handlers::chat::ingest_events::interrupted_steps(chat, &ledger, &key, 2);
    assert_eq!(previous.len(), 1, "the retry must inherit the interrupted step");
    assert_eq!(previous[0].result, "buyer-4817");
    assert!(!previous[0].call_xml.contains("fixture-secret-1234"));
    // The retry repeats the same call (unredacted, as the model wrote it): kept once
    let combined = crate::handlers::chat::ingest_events::combine_steps(previous.clone(), vec![step]);
    assert_eq!(combined.len(), 1, "{combined:?}");
    store.delete_session(chat).unwrap();
    external::forget_external(chat);
}
