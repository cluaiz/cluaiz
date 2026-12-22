use super::{certainty::uncertain, frames::RATE};
fn tone(samples: usize, level: i16) -> Vec<i16> {
    (0..samples)
        .map(|i| if i % 40 < 20 { level } else { -level })
        .collect()
}
#[test]
fn clear_speech_in_any_script_is_answered() {
    let second = tone(RATE, 3000);
    for text in ["Yes.", "हाँ", "はい", "كيف حالك؟", "42", "Add (two) rows"] {
        assert!(!uncertain(&second, text), "{text}");
    }
    assert!(!uncertain(&tone(RATE / 4, 200), "No"), "a quiet short word");
}
#[test]
fn text_from_silence_or_a_touch_is_not_answered() {
    assert!(uncertain(&vec![0; RATE * 2], "Thank you."));
    assert!(uncertain(&tone(RATE * 2, 20), "Thank you."));
    assert!(uncertain(&tone(RATE / 20, 3000), "you"));
    assert!(uncertain(&[], "you"));
}
#[test]
fn text_that_is_not_speech_is_not_answered() {
    let second = tone(RATE, 3000);
    for text in ["", " ... ", "♪♪", "[Music]", "(applause)", "［音楽］"] {
        assert!(uncertain(&second, text), "{text}");
    }
    assert!(uncertain(&second, &"so ".repeat(60)));
}
