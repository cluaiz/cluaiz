use super::failure::*;
use cluaiz_cep::CepError;
use serde_json::json;
#[test]
fn a_failure_names_its_role_and_a_stable_reason() {
    let late = CepError::timeout("Turn took too long");
    assert_eq!(
        report(Role::Chat, &late),
        json!({"role":"chat","reason":"deadline","retryable":true})
    );
    let busy = CepError::unavailable("speech_busy", "x");
    assert_eq!(
        report(Role::Tts, &busy),
        json!({"role":"tts","reason":"speech_busy","retryable":true})
    );
    let gone = CepError::not_found("model_not_found", "x");
    assert_eq!(
        report(Role::Stt, &gone),
        json!({"role":"stt","reason":"model_not_found","retryable":false})
    );
}
#[test]
fn details_never_reach_the_client() {
    for e in [
        CepError::internal("trace-7"),
        CepError::unavailable("C:/models/private.gguf", "C:/models/private.gguf"),
    ] {
        let text = report(Role::Stt, &e).to_string();
        assert!(!text.contains("private") && !text.contains("trace"), "{text}");
    }
}
#[test]
fn a_busy_chat_is_not_a_broken_chat() {
    let body = json!({"error":{"message":"m","type":"rate_limit_error","code":"busy"}});
    let busy = report(Role::Chat, &from_chat(429, &body));
    assert_eq!(busy, json!({"role":"chat","reason":"busy","retryable":true}));
    let refused = json!({"error":{"type":"permission_error","code":"read_only"}});
    let refused = report(Role::Chat, &from_chat(403, &refused));
    assert_eq!(refused["reason"], "read_only");
    assert_eq!(refused["retryable"], false);
    let empty = report(Role::Chat, &from_chat(500, &json!(null)));
    assert_eq!(empty["reason"], "chat_failed");
}
#[test]
fn a_job_names_only_reasons_that_are_known() {
    assert_eq!(constant(&CepError::timeout("x")), "deadline");
    assert_eq!(constant(&CepError::unavailable("provider_error", "C:/x")), "provider_error");
    assert_eq!(constant(&CepError::unavailable("C:/x", "C:/x")), "worker_failed");
    assert!(again("busy") && !again("forbidden") && !again("exceed_context_size_error"));
}
