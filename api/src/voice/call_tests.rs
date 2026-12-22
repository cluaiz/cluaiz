use super::{call::*, playback::Error, session_tests::call};
use cluaiz_cep::TaskStore;
use std::sync::Arc;
fn open() -> Call {
    Call::new(
        call().owner().clone(),
        Arc::new(TaskStore::new(2, 10000, 10000)),
    )
}
#[test]
fn only_final_certain_turns_can_reach_work_or_playback() {
    let mut c = open();
    let Packet::Transcribe(t, pcm) = c.input(1, 1, &[1, 0], true).unwrap() else {
        panic!()
    };
    assert_eq!(pcm, [1]);
    assert_eq!(
        c.transcript(&t, "yes", false, false),
        Transcript::Caption("yes")
    );
    assert!(c.work_for(&t).is_none());
    assert_eq!(c.start_audio(&t, 16000), Err(Error::Invalid));
    assert_eq!(c.transcript(&t, "yes", true, true), Transcript::Repeat);
    assert!(c.work_for(&t).is_none());
    assert_eq!(c.transcript(&t, "yes", true, false), Transcript::Ignore);
}
