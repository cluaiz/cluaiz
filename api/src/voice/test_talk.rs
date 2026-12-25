use super::talk::{same, tasks, News};
use serde_json::{json, Value};
use std::time::Duration;
const AFTER: Duration = Duration::from_secs(20);
fn step(task: &str, text: &str) -> Value {
    json!({"task_id":task,"title":"Rivers","agent_name":"Researcher","tool":"web_search","text":text})
}
#[test]
fn nothing_new_means_silence() {
    let mut news = News::default();
    assert_eq!(news.pause(AFTER), None);
    news.event("job.started", &step("t_1", "find rivers"));
    assert_eq!(news.pause(AFTER), None, "the user was there when it started");
    news.event("job.step", &step("t_1", "longest rivers"));
    assert!(news.pause(AFTER).is_some());
    assert_eq!(news.pause(Duration::ZERO), None, "switched off");
    assert_eq!(news.take()[0].line, "Researcher (\"Rivers\"): web_search longest rivers");
    assert_eq!(news.pause(AFTER), None, "told");
}
#[test]
fn the_pauses_grow_until_the_user_speaks() {
    let mut news = News::default();
    let mut pauses = Vec::new();
    for n in 0..8 {
        news.event("job.step", &step("t_1", &format!("page {n}")));
        news.event("job.step", &step("t_1", &format!("file {n}")));
        pauses.push(news.pause(AFTER).unwrap().as_secs());
        news.take();
        news.told("x");
    }
    assert_eq!(pauses, [20, 40, 60, 80, 100, 120, 120, 120]);
    news.heard_user();
    news.event("job.step", &step("t_1", "one thing only"));
    assert_eq!(news.pause(AFTER), Some(AFTER * 2), "little happened");
}
#[test]
fn what_ended_or_waits_is_left_to_its_report() {
    for kind in ["job.done", "job.failed", "job.stopped", "job.approval"] {
        let mut news = News::default();
        news.event("job.step", &step("t_1", "a"));
        news.event("job.step", &step("t_2", "b"));
        news.event(kind, &json!({"task_id":"t_1"}));
        let left = news.take();
        assert_eq!(tasks(&left), ["t_2"], "{kind}");
        // It came too late to be told, and one of its jobs ended meanwhile
        news.event("job.step", &step("t_3", "c"));
        news.put_back(left, |task| task != "t_2");
        assert_eq!(tasks(&news.take()), ["t_3"]);
    }
}
#[test]
fn many_steps_and_the_same_step_twice_do_not_pile_up() {
    let mut news = News::default();
    for n in 0..100 {
        news.event("job.step", &step("t_1", &format!("page {n}")));
        news.event("job.step", &step("t_1", &format!("page {n}")));
    }
    let steps = news.take();
    assert_eq!(steps.len(), 24);
    assert!(steps[23].line.ends_with("page 99"));
    assert!(same("She reads the page, now.", "she reads the page now") && !same("one", "two"));
}
