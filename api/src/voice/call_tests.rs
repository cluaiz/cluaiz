use super::{call::*, playback::Error, session::State, session_tests::call};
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
#[test]
fn interrupt_rejects_callback_then_a_new_turn_can_finish() {
    let mut c = open();
    let Packet::Transcribe(t, _) = c.input(1, 1, &[1, 0], true).unwrap() else {
        panic!()
    };
    assert_eq!(
        c.transcript(&t, "¿Cómo?", true, false),
        Transcript::Chat("¿Cómo?")
    );
    c.start_audio(&t, 24000).unwrap();
    c.queue(&t, &[1, 2], true).unwrap();
    assert!(!c.played(&t, 1, 1, false).unwrap());
    assert!(c.interrupt(t.generation));
    assert!(c.output().is_none());
    let Packet::Transcribe(next, _) = c.input(1, 2, &[1, 0], true).unwrap() else {
        panic!()
    };
    assert_eq!(
        c.transcript(&next, "例", true, false),
        Transcript::Chat("例")
    );
    c.start_audio(&next, 16000).unwrap();
    assert_eq!(c.queue(&t, &[42], true), Err(Error::Stale));
    c.queue(&next, &[42], true).unwrap();
    assert!(c.played(&next, 1, 1, true).unwrap());
    assert_eq!(c.session().state(), State::Listening);
    assert!(c.pause());
    assert!(c.resume(2));
    c.end();
    assert!(c.input(2, 1, &[1, 0], true).is_err());
}
