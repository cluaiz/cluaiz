use super::{frames::*, session_tests::call};
#[test]
fn retries_are_idempotent_and_release_can_be_empty() {
    let mut s = call();
    let mut c = Capture::new(&s);
    let bytes = vec![1; FRAME * 2];
    assert_eq!(c.push(&s, 1, 2, &bytes, false), Err(Error::Gap(1)));
    assert_eq!(c.push(&s, 1, 1, &bytes, false), Ok(Input::Accepted));
    assert_eq!(c.push(&s, 1, 1, &bytes, true), Err(Error::Conflict));
    assert_eq!(c.push(&s, 1, 1, &bytes, false), Ok(Input::Replay));
    assert_eq!(
        c.push(&s, 1, 2, &[], true),
        Ok(Input::Final(vec![257; FRAME]))
    );
    s.begin(1).unwrap();
    assert_eq!(c.push(&s, 1, 2, &[], true), Ok(Input::Replay));
    assert_eq!(c.push(&s, 1, 3, &bytes, false), Err(Error::NotListening));
}
#[test]
fn invalid_packets_or_old_epochs_never_join_audio() {
    let mut s = call();
    let mut c = Capture::new(&s);
    for bytes in [vec![], vec![1], vec![0; FRAME * 16 + 2]] {
        assert_eq!(c.push(&s, 1, 1, &bytes, true), Err(Error::Invalid));
    }
    c.push(&s, 1, 1, &vec![0; FRAME * 2], false).unwrap();
    s.pause();
    s.resume(2);
    c.reset(&s);
    assert_eq!(c.push(&s, 1, 2, &[], true), Err(Error::Stale));
    assert_eq!(
        c.push(&s, 2, 1, &[0, 128], true),
        Ok(Input::Final(vec![-32768]))
    );
}
#[test]
fn utterance_length_is_bounded() {
    let s = call();
    let mut c = Capture::new(&s);
    let block = vec![0; FRAME * 2];
    for i in 1..=1875 {
        c.push(&s, 1, i, &block, false).unwrap();
    }
    assert_eq!(c.push(&s, 1, 1876, &[0, 0], true), Err(Error::TooLong));
}
#[test]
fn final_seals_input_until_the_next_turn_and_capture_is_call_bound() {
    let mut s = call();
    let mut c = Capture::new(&s);
    assert_eq!(c.push(&call(), 1, 1, &[0, 1], true), Err(Error::Stale));
    c.push(&s, 1, 1, &[0, 1], true).unwrap();
    assert_eq!(c.push(&s, 1, 2, &[0, 1], true), Err(Error::NotListening));
    let turn = s.begin(1).unwrap();
    assert!(s.finish(&turn));
    assert_eq!(c.push(&s, 1, 2, &[1, 0], true), Ok(Input::Final(vec![1])));
    s.end();
    assert_eq!(c.push(&s, 1, 2, &[1, 0], true), Err(Error::Stale));
}
#[test]
fn stale_samples_do_not_validate_an_empty_release_or_exhaust_capacity() {
    let mut s = call();
    let mut c = Capture::new(&s);
    for seq in 1..=1875 {
        c.push(&s, 1, seq, &[0; FRAME * 2], false).unwrap();
    }
    let t = s.begin(1).unwrap();
    assert!(s.finish(&t));
    assert_eq!(c.push(&s, 1, 1876, &[], true), Err(Error::Invalid));
    assert_eq!(
        c.push(&s, 1, 1876, &[1, 0], true),
        Ok(Input::Final(vec![1]))
    );
}
