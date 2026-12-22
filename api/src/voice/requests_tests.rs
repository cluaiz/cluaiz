use super::requests::*;
use serde_json::json;
use std::time::{Duration, Instant};
#[test]
fn a_repeated_request_returns_its_first_job_until_it_expires() {
    let (mut r, now) = (Requests::new(4, 4, Duration::from_secs(60)), Instant::now());
    assert_eq!(r.find("a", "1", [1; 32], now).unwrap(), None);
    r.keep("a", "1", [1; 32], now, json!({"task_id":"t"}));
    let again = r.find("a", "1", [1; 32], now).unwrap();
    assert_eq!(again, Some(json!({"task_id":"t"})));
    let changed = r.find("a", "1", [2; 32], now).unwrap_err();
    assert_eq!(changed.kind(), Some("request_conflict"));
    assert_eq!(r.find("b", "1", [2; 32], now).unwrap(), None);
    let later = now + Duration::from_secs(60);
    assert_eq!(r.find("a", "1", [2; 32], later).unwrap(), None);
}
#[test]
fn one_user_cannot_take_the_room_of_another() {
    let (mut r, now) = (Requests::new(3, 2, Duration::from_secs(60)), Instant::now());
    for id in ["1", "2"] {
        assert!(r.find("a", id, [1; 32], now).unwrap().is_none());
        r.keep("a", id, [1; 32], now, json!(id));
    }
    let full = r.find("a", "3", [1; 32], now).unwrap_err();
    assert_eq!(full.kind(), Some("work_limit"));
    assert!(r.find("a", "2", [1; 32], now).unwrap().is_some());
    assert!(r.find("b", "3", [1; 32], now).unwrap().is_none());
    r.keep("b", "3", [1; 32], now, json!("b"));
    assert!(r.find("c", "1", [1; 32], now).is_err());
}
