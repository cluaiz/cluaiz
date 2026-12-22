use super::{playback::*, session_tests::call};
#[test]
fn playback_requires_ordered_consumption() {
    let mut s = call();
    let t = s.begin(1).unwrap();
    let mut p = Playback::new(&s, &t, 24000).unwrap();
    p.enqueue(&s, &[1, 2, 3], false).unwrap();
    p.enqueue(&s, &[4, 5], true).unwrap();
    let g = t.generation;
    assert_eq!(p.played(&mut s, g, 2, 2, true), Err(Error::OutOfOrder));
    assert_eq!(p.played(&mut s, g, 1, 2, false), Ok(false));
    assert_eq!(p.played(&mut s, g, 1, 1, false), Err(Error::Invalid));
    assert_eq!(p.played(&mut s, g, 1, 2, true), Err(Error::Invalid));
    assert_eq!(p.played(&mut s, g, 1, 3, true), Ok(false));
    assert_eq!(p.played(&mut s, g, 1, 3, true), Ok(false));
    assert_eq!(p.played(&mut s, g, 2, 2, true), Ok(true));
    assert!(p.pending(&s, 0).next().is_none());
}
#[test]
fn pressure_and_stale_audio() {
    let mut s = call();
    let t = s.begin(1).unwrap();
    let mut p = Playback::new(&s, &t, 44100).unwrap();
    for id in 1..=8 {
        assert_eq!(p.enqueue(&s, &vec![0; 11025], false), Ok(id));
    }
    assert_eq!(p.enqueue(&s, &[3], false), Err(Error::Full));
    assert_eq!(p.pending(&s, 3).count(), 5);
    assert!(s.interrupt(t.generation));
    assert_eq!(p.pending(&s, 0).count(), 0);
    assert_eq!(
        p.played(&mut s, t.generation, 1, 11025, true),
        Err(Error::Stale)
    );
    assert_eq!(p.enqueue(&s, &[3], false), Err(Error::Stale));
}
#[test]
fn interrupted_before_the_next_read() {
    let mut s = call();
    let t = s.begin(1).unwrap();
    let mut p = Playback::new(&s, &t, 16000).unwrap();
    p.enqueue(&s, &[42], true).unwrap();
    let mut parts = p.pending(&s, 0);
    assert!(s.interrupt(t.generation));
    assert!(parts.next().is_none());
}
