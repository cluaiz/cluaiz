use super::turn::*;
fn settings() -> Settings {
    Settings {
        on: 0.5,
        off: 0.3,
        complete: 0.5,
        interrupt: 0.7,
        min_ms: 64,
        quiet_ms: 64,
        wait_ms: 128,
        interrupt_ms: 96,
    }
}
#[test]
fn thinking_pause_is_not_a_turn() {
    let mut e = Endpoint::new(settings()).unwrap();
    assert_eq!(e.frame(1., false), Some(Decision::Listen));
    assert_eq!(e.frame(1., false), Some(Decision::Start));
    e.frame(0., false);
    assert_eq!(e.frame(0., false), Some(Decision::Check(0)));
    e.frame(1., false);
    assert_eq!(e.result(0, 1.), None);
    e.frame(0., false);
    assert_eq!(e.frame(0., false), Some(Decision::Check(1)));
    assert_eq!(e.result(1, 0.8), Some(Decision::Commit));
    assert_eq!(e.result(1, 0.8), None);
}
#[test]
fn short_noise_is_ignored_and_timeout_does_not_authorize() {
    let mut e = Endpoint::new(settings()).unwrap();
    for v in [1., 0., 0.6, 0.8, 0.9] {
        assert_eq!(e.frame(v, true), Some(Decision::Listen));
    }
    assert_eq!(e.frame(0.8, true), Some(Decision::Interrupt));
    e.frame(0., false);
    e.frame(0., false);
    assert_eq!(e.result(0, 0.1), Some(Decision::Listen));
    assert_eq!(e.result(0, 1.), None);
    e.frame(0., false);
    assert_eq!(e.frame(0., false), Some(Decision::Clarify));
}
#[test]
fn invalid_settings_and_scores_fail_closed() {
    assert!(Endpoint::new(Settings {
        on: f32::NAN,
        ..settings()
    })
    .is_none());
    assert!(Endpoint::new(Settings {
        quiet_ms: 129,
        ..settings()
    })
    .is_none());
    assert_eq!(Endpoint::new(settings()).unwrap().frame(-1., false), None);
}
#[test]
fn only_requested_scores_count_and_mode_change_restarts_threshold() {
    assert!(Endpoint::new(Settings {
        quiet_ms: 33,
        wait_ms: 64,
        ..settings()
    })
    .is_none());
    let mut e = Endpoint::new(settings()).unwrap();
    for playing in [false, true, true] {
        assert_eq!(e.frame(1.0, playing), Some(Decision::Listen));
    }
    assert_eq!(e.frame(1.0, true), Some(Decision::Interrupt));
    e.frame(0.0, false);
    assert_eq!(e.frame(0.0, false), Some(Decision::Check(0)));
    assert_eq!(e.result(0, 0.2), Some(Decision::Listen));
    assert_eq!(e.result(1, 1.0), None);
}
