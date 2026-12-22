use super::{commands::*, refusal::conflict};
use serde_json::json;
#[test]
fn a_refused_command_uses_its_number_and_the_next_one_runs() {
    let mut c = Commands::default();
    assert!(c.admit(1, "a", ("voice.pause", [1; 32])).is_ok());
    let refused = c.answered(1, "a", ("voice.pause", [1; 32]), Err(conflict("stale_turn", "x", json!({}))));
    assert_eq!(c.admit(1, "a", ("voice.pause", [1; 32])).unwrap_err(), refused);
    assert!(c.admit(2, "b", ("voice.pause", [2; 32])).is_ok());
    let done = c.answered(2, "b", ("voice.pause", [2; 32]), Ok(json!("paused")));
    assert_eq!(c.admit(2, "b", ("voice.pause", [2; 32])).unwrap_err(), done);
}
#[test]
fn a_wrong_number_is_told_the_expected_one() {
    let mut c = Commands::default();
    let _ = c.answered(1, "a", ("voice.pause", [1; 32]), Ok(json!(1)));
    for (cmd, key, reason) in [
        (5, "e", "cmd_out_of_order"),
        (1, "b", "request_conflict"),
        (2, "a", "request_conflict"),
    ] {
        let refused = c.admit(cmd, key, ("voice.pause", [9; 32])).unwrap_err().unwrap_err();
        assert_eq!(refused.kind(), Some(reason));
        assert_eq!(refused.data.unwrap()["expected_cmd"], 2);
    }
    for other in [("voice.pause", [2; 32]), ("voice.resume", [1; 32])] {
        assert!(c.admit(1, "a", other).unwrap_err().is_err());
    }
}
#[test]
fn old_answers_are_forgotten_and_counting_goes_on() {
    let mut c = Commands::default();
    for n in 1..=200u64 {
        assert!(c.admit(n, &n.to_string(), ("voice.pause", [0; 32])).is_ok());
        let _ = c.answered(n, &n.to_string(), ("voice.pause", [0; 32]), Ok(json!(n)));
    }
    assert_eq!(c.expected(), 201);
    assert!(c.admit(1, "1", ("voice.pause", [0; 32])).unwrap_err().is_err());
}
