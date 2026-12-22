use super::policy::*;
use cluaiz_cep::{Principal, Scope};
fn key(groups: &[&str]) -> Principal {
    let mut p = Principal::owner();
    p.owner = false;
    p.scopes = vec![Scope::Read, Scope::Write, Scope::Exec];
    p.groups = Some(groups.iter().map(|g| g.to_string()).collect());
    p
}
#[test]
fn a_key_needs_every_group_its_call_or_job_uses() {
    assert!(allow(&Principal::owner(), &CALL).is_ok());
    assert!(allow(&key(&["voice", "sessions", "audio", "chat"]), &CALL).is_ok());
    assert!(allow(&key(&["work", "sessions", "agents", "chat"]), &WORK).is_ok());
    let missing = allow(&key(&["voice", "sessions", "audio"]), &CALL).unwrap_err();
    assert_eq!(missing.data.unwrap()["needs"], "group chat");
    let missing = allow(&key(&["work", "sessions", "chat"]), &WORK).unwrap_err();
    assert_eq!(missing.data.unwrap()["needs"], "group agents");
    let mut reader = key(&["voice", "sessions", "audio", "chat"]);
    reader.scopes = vec![Scope::Read];
    assert!(allow(&reader, &CALL).is_err());
}
#[test]
fn background_work_never_takes_the_only_slot() {
    for slots in [0, 1] {
        let refused = background(slots).unwrap_err();
        assert_eq!(refused.kind(), Some("needs_2_slots"));
        assert!(refused.message.contains("serving.slots"));
    }
    assert!(background(2).is_ok() && background(8).is_ok());
}
