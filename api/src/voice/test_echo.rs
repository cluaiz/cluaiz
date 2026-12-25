use super::echo::Echo;
use std::time::{Duration, Instant};
const SENTENCE: &str = "The first train to Jaipur leaves at six in the morning from platform four.";
fn s(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds)
}
/// The voice says `text` from 0 to `length`, and something is recorded from `began` to `ended`
fn echo(text: &str, length: f64, (began, ended): (f64, f64), transcript: &str) -> bool {
    let start = Instant::now();
    let mut echo = Echo::default();
    echo.says(1, text);
    echo.heard(1, start + s(0.1), s(0.1));
    echo.heard(1, start + s(length), s(0.1));
    echo.says(2, "This one was never heard, because the user had stopped the voice before it.");
    echo.during(start + s(began), start + s(ended), &[]).holds(transcript)
}
#[test]
fn what_the_voice_says_is_not_taken_for_the_user() {
    assert!(echo(SENTENCE, 5.0, (0.2, 5.5), SENTENCE));
    // Only a part of it was recorded, with errors, other signs and another case
    assert!(echo(SENTENCE, 5.0, (1.0, 4.0), "train to jay pur leaves, at 6 in the morning"));
    assert!(echo("कल सुबह दिल्ली में हल्की बारिश होगी, छाता ले जाना।", 4.0, (0.3, 4.4), "कल सुबा दिल्ली में हलकी बारिश होगी छाता ले जाना"));
    assert!(echo("明天早上会下雨，记得带伞出门。", 3.0, (0.1, 3.4), "明天早上会下雨记得带伞"));
}
#[test]
fn a_user_who_talks_over_the_voice_is_heard() {
    for said in ["yes", "at six", "haan", "stop", "No wait, I want to go to Udaipur instead", "platform kitne number hai"] {
        assert!(!echo(SENTENCE, 5.0, (1.0, 4.0), said), "{said}");
    }
}
#[test]
fn a_sentence_that_is_repeated_on_purpose_is_kept() {
    // After the voice had ended: a loudspeaker cannot say so much in its last moment
    assert!(!echo(SENTENCE, 5.0, (6.0, 10.0), SENTENCE));
    assert!(!echo(SENTENCE, 5.0, (5.2, 9.0), SENTENCE));
    // The same words inside a longer sentence
    let quote = format!("You said {SENTENCE} but I read on their page that it goes at seven, so please look again");
    assert!(!echo(SENTENCE, 5.0, (1.0, 9.0), &quote));
}
/// The App tells what it read aloud: that is not bound to the time of a call's own voice
#[test]
fn a_text_the_app_read_aloud_is_known() {
    let (echo, now) = (Echo::default(), Instant::now());
    let heard = echo.during(now, now + s(3.0), &[SENTENCE.to_owned()]);
    assert!(heard.holds("leaves at six in the morning"));
    assert!(!heard.holds("yes at six"));
    assert!(!heard.holds("Please book the train for two people"));
    assert!(!Echo::default().during(now, now + s(3.0), &[]).holds(SENTENCE));
}
#[test]
fn a_minute_of_speech_is_compared_quickly() {
    let (long, start) = (SENTENCE.repeat(50), Instant::now());
    assert!(echo(&long, 240.0, (100.0, 160.0), &SENTENCE.repeat(12)));
    assert!(start.elapsed() < s(2.0), "{:?}", start.elapsed());
}
