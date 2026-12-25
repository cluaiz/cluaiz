use super::{frames::RATE, unsaid::*};
#[test]
fn a_turn_stopped_while_it_listens_gives_its_sound_to_the_next() {
    let mut u = Unsaid::default();
    assert_eq!(u.hear(vec![1, 2]), [1, 2]);
    u.stopped();
    assert_eq!(u.hear(vec![3]), [1, 2, 3]);
    u.stopped();
    assert_eq!(u.hear(vec![4]), [1, 2, 3, 4], "each sound once");
    u.said("all of it");
    assert!(!u.waits());
    u.stopped();
    assert!(u.waits());
    assert_eq!(u.hear(vec![5]), [5]);
    u.said("and more");
    assert_eq!(u.take().text, "all of it and more");
    u.stopped();
    u.said("next");
    assert_eq!(u.take().text, "next", "the chat has the words before");
}
#[test]
fn a_question_the_chat_did_not_write_comes_back_in_its_place() {
    let mut u = Unsaid::default();
    u.said("one");
    let first = u.take();
    u.said("two");
    u.put_back(first);
    assert_eq!(u.take().text, "one two");
    u.said("three");
    let third = u.take();
    u.forget();
    u.put_back(third);
    u.said("four");
    assert_eq!(u.take().text, "four", "stopped by hand");
}
#[test]
fn a_failed_turn_leaves_nothing_and_the_sound_has_a_limit() {
    let mut u = Unsaid::default();
    u.hear(vec![1]);
    u.over();
    u.stopped();
    assert_eq!(u.hear(vec![2]), [2]);
    u.stopped();
    assert_eq!(u.hear(vec![3; 60 * RATE]).len(), 60 * RATE);
}
