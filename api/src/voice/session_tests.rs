use super::session::*;
pub fn call() -> Session {
    Session::new(Owner {
        principal: "user".into(),
        organization: "org".into(),
        project: None,
        chat: "chat".into(),
    })
}
#[test]
fn barge_in_fences_late_callbacks() {
    let mut s = call();
    let first = s.begin(1).unwrap();
    assert!(s.begin(1).is_none());
    assert!(s.playback_started(&first));
    assert!(s.interrupt(first.generation));
    assert!(first.cancelled());
    assert!(s.resume(1));
    let next = s.begin(1).unwrap();
    assert!(!s.finish(&first));
    assert!(!s.interrupt(first.generation));
    assert!(s.finish(&next));
    assert!(!s.playback_started(&next));
}
#[test]
fn epoch_and_call_are_both_required() {
    let mut a = call();
    let mut b = call();
    let old = a.begin(1).unwrap();
    let other = b.begin(1).unwrap();
    assert!(!a.accepts(&other));
    assert!(a.pause());
    assert!(!a.resume(1));
    assert!(a.resume(2));
    assert!(a.begin(1).is_none());
    assert!(old.cancelled());
    assert!(!other.cancelled());
    drop(b);
    assert!(other.cancelled());
}
#[test]
fn failed_and_ended_calls_cannot_resume() {
    let mut s = call();
    let t = s.begin(1).unwrap();
    s.fail();
    assert!(t.cancelled());
    assert!(!s.resume(1));
    assert!(!s.pause());
    s.end();
    s.end();
    s.fail();
    assert_eq!(s.state(), State::Ended);
    assert!(s.begin(s.epoch()).is_none());
}
