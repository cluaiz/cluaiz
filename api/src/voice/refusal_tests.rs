use super::{call::Call, frames::FRAME, refusal::packet, session_tests::call};
use cluaiz_cep::TaskStore;
use std::sync::Arc;
#[test]
fn a_refused_packet_says_why_and_what_comes_next() {
    let tasks = Arc::new(TaskStore::new(1, 1000, 1000));
    let mut c = Call::new(call().owner().clone(), tasks);
    let frame = [0; FRAME * 2];
    c.input(1, 1, &frame, false).unwrap();
    let mut refused = |epoch, seq, pcm: &[u8], end| {
        let why = c.input(epoch, seq, pcm, end).err().unwrap();
        let data = packet(&why, &c).data.unwrap();
        (data["type"].as_str().unwrap().to_owned(), data["expected_seq"].as_u64().unwrap())
    };
    assert_eq!(refused(1, 4, &frame, false), ("packet_gap".into(), 2));
    assert_eq!(refused(2, 2, &frame, false), ("stale_epoch".into(), 2));
    assert_eq!(refused(1, 1, &frame, true), ("packet_conflict".into(), 2));
    assert_eq!(refused(1, 2, &[0; 3], false), ("invalid_packet".into(), 2));
    for seq in 2..=1875 {
        c.input(1, seq, &frame, false).unwrap();
    }
    let why = c.input(1, 1876, &frame, false).err().unwrap();
    let data = packet(&why, &c).data.unwrap();
    assert_eq!((data["type"].as_str(), data["state"].as_str()), (Some("too_long"), Some("listening")));
    // The utterance is not lost: an empty final packet ends it
    assert!(c.input(1, 1876, &[], true).is_ok());
    let why = c.input(1, 1877, &frame, false).err().unwrap();
    assert_eq!(packet(&why, &c).kind(), Some("not_listening"));
}
#[test]
fn an_error_keeps_its_reason_and_gets_its_role() {
    use super::{failure::Role, refusal::for_role};
    let gone = for_role(Role::Tts, cluaiz_cep::CepError::not_found("model_not_found", "x"));
    assert_eq!((gone.kind(), &gone.data.as_ref().unwrap()["role"]), (Some("model_not_found"), &"tts".into()));
    let bare = for_role(Role::Stt, cluaiz_cep::CepError::parse_error());
    assert_eq!(bare.data.unwrap()["role"], "stt");
}
