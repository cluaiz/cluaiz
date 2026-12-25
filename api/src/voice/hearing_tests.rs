use super::{frames::{FRAME, RATE}, hearing::*};
use std::time::{Duration, Instant};

fn tone(frames: usize, level: i16) -> Vec<i16> {
    (0..frames * FRAME).map(|i| if i % 2 == 0 { level } else { -level }).collect()
}
fn ear(parts: &[(usize, i16)]) -> Ear {
    let mut ear = Ear::default();
    for &(frames, level) in parts {
        // In packets that fit no frame
        tone(frames, level).chunks(700).for_each(|packet| ear.hear(packet));
    }
    ear
}
/// Without a doubt of the model
fn hear<'a>(c: &mut Caption, text: &'a str, pass: Pass) -> Option<&'a str> {
    c.hear(text, text.len(), pass)
}
const MS: fn(u64) -> Duration = Duration::from_millis;

#[test]
fn the_end_of_the_voice_is_found_over_the_noise_of_the_room() {
    assert_eq!(ear(&[(10, 100)]).voice_end(), 0);
    assert_eq!(ear(&[(5, 100), (20, 3000), (9, 100)]).voice_end(), 25 * FRAME);
    // A loud fan (level 0.012): more than the least level, less than the voice
    assert_eq!(ear(&[(5, 400), (20, 6000), (9, 400)]).voice_end(), 25 * FRAME);
    // The same recording, whatever the size of its packets
    let mut whole = Ear::default();
    whole.hear(&[tone(5, 100), tone(20, 3000)].concat());
    assert_eq!(whole.samples(), ear(&[(5, 100), (20, 3000)]).samples());
    assert_eq!(whole.voice_end(), 25 * FRAME);
}
#[test]
fn passes_follow_the_speed_of_the_model_and_a_pause_comes_first() {
    let (mut plan, start) = (Plan::new(MS(200), 50), Instant::now());
    assert_eq!(plan.next(&ear(&[(4, 100), (3, 3000)]), start), Err(None), "too little voice");
    assert_eq!(plan.next(&ear(&[(4, 100), (12, 3000)]), start), Ok(Pass::Quick));
    // The first one loaded the model: it says nothing about the speed
    plan.done(Pass::Quick, 16 * FRAME, start, start + MS(9000));
    assert_eq!(plan.next(&ear(&[(4, 100), (12, 3000)]), start + MS(9000)), Err(None), "nothing new");
    let talking = ear(&[(4, 100), (60, 3000)]);
    assert_eq!(plan.next(&talking, start + MS(9000)), Ok(Pass::Quick));
    plan.done(Pass::Quick, 40 * FRAME, start + MS(9000), start + MS(9400));
    assert_eq!(plan.next(&talking, start + MS(9500)), Err(Some(start + MS(9800))), "half of the time it rests");
    assert_eq!(plan.next(&talking, start + MS(9800)), Ok(Pass::Quick));
    // A pause does not wait
    let paused = ear(&[(4, 100), (60, 3000), (6, 100)]);
    assert_eq!(plan.next(&paused, start + MS(9500)), Ok(Pass::Whole));
    plan.done(Pass::Whole, 70 * FRAME, start + MS(9500), start + MS(9900));
    assert_eq!(plan.next(&paused, start + MS(20_000)), Err(None), "read once");
    let on = ear(&[(4, 100), (60, 3000), (6, 100), (10, 3000)]);
    assert_eq!(plan.next(&on, start + MS(20_000)), Ok(Pass::Quick));
}
#[test]
fn a_slow_machine_transcribes_at_pauses_only() {
    let (mut plan, start) = (Plan::new(MS(200), 100), Instant::now());
    plan.done(Pass::Quick, FRAME, start, start);
    plan.done(Pass::Quick, 2 * FRAME, start, start + MS(2500));
    let later = start + Duration::from_secs(60);
    assert_eq!(plan.next(&ear(&[(4, 100), (60, 3000)]), later), Err(None));
    assert_eq!(plan.next(&ear(&[(4, 100), (60, 3000), (8, 100)]), later), Ok(Pass::Whole));
}
#[test]
fn a_shown_word_changes_only_when_two_passes_agree() {
    let mut c = Caption::default();
    assert_eq!(hear(&mut c, "What", Pass::Quick), None, "its sound may be cut");
    assert_eq!(hear(&mut c, "What is the cap", Pass::Quick), Some("What is the"));
    assert_eq!(hear(&mut c, "What is the capital of", Pass::Quick), Some("What is the capital"));
    assert_eq!(hear(&mut c, "What is the capital.", Pass::Quick), None, "never shorter");
    assert_eq!(hear(&mut c, "What is a capital of Fra", Pass::Quick), None, "heard once");
    assert_eq!(hear(&mut c, "What is a capital of France", Pass::Quick), Some("What is a capital of"));
    assert_eq!(hear(&mut c, "What is a capital of France", Pass::Quick), Some("What is a capital of France"), "heard twice");
    assert_eq!(hear(&mut c, "What is the capital of France?", Pass::Whole), Some("What is the capital of France?"));
    assert_eq!(hear(&mut c, "What is the capital of France?", Pass::Whole), None);
    assert_eq!(hear(&mut c, "", Pass::Quick), None);
}
#[test]
fn a_doubtful_word_waits_until_it_is_said_twice() {
    let mut c = Caption::default();
    assert_eq!(c.hear("What is their cap", "What is".len(), Pass::Quick), Some("What is"));
    assert_eq!(c.hear("What is their capital", "What is th".len(), Pass::Quick), Some("What is their"), "said twice");
    let mut c = Caption::default();
    assert_eq!(c.hear("Quit", 0, Pass::Quick), None);
    assert_eq!(c.hear("What is the", 0, Pass::Whole), Some("What is the"), "a pause shows all");
}
#[test]
fn words_of_every_script_are_held_back_whole() {
    let mut c = Caption::default();
    assert_eq!(hear(&mut c, "भारत की राजधानी क्या", Pass::Quick), Some("भारत की राजधानी"));
    assert_eq!(hear(&mut c, "भारत की राजधानी क्या है", Pass::Quick), Some("भारत की राजधानी क्या"));
    let mut c = Caption::default();
    assert_eq!(hear(&mut c, "法国的首", Pass::Quick), Some("法国的"));
    assert_eq!(hear(&mut c, "法国的首都是", Pass::Quick), Some("法国的首都"));
    // The recording is at 16 kHz; a frame is 32 ms
    assert_eq!(1000 * FRAME / RATE, 32);
}
