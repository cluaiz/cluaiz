use super::*;
#[test]
fn tail_is_left_padded_and_normalized() {
    assert!(normalized_tail(&[]).is_err());
    let w = normalized_tail(&[0, i16::MAX]).unwrap();
    assert_eq!(w.len(), WINDOW);
    assert!(w[0] < 0. && w[WINDOW - 1] > 0.);
    assert!(w.iter().all(|x| x.is_finite()));
    let mut long = vec![123; WINDOW + 1];
    long[0] = i16::MIN;
    assert!(normalized_tail(&long).unwrap().iter().all(|&v| v == 0.));
}
#[test]
fn invalid_scores_are_rejected() {
    assert!(validated_score(&[]).is_err());
    assert!(validated_score(&[f32::NAN]).is_err());
    assert!(validated_score(&[1.01]).is_err());
    assert!(validated_score(&[0., 1.]).is_err());
    assert_eq!(validated_score(&[0.51]).unwrap(), 0.51);
}
#[test]
fn detector_reset_clears_stream_history() {
    let mut state = SileroState::default();
    state.history.fill(1.);
    state.state.fill(2.);
    state.reset();
    assert_eq!(state.history, [0.; HISTORY]);
    assert_eq!(state.state, [0.; 256]);
}
