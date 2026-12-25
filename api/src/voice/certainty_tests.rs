use super::{certainty::{garbled, speechless}, frames::RATE};
fn uncertain(pcm: &[i16], text: &str) -> bool {
    speechless(pcm, text) || garbled(pcm, text)
}
/// Sound with the syllables of speech: 200 ms loud, 100 ms at a third of it
fn tone(samples: usize, level: i16) -> Vec<i16> {
    let level = |i: usize| if i % (RATE * 3 / 10) < RATE / 5 { level } else { level / 3 };
    (0..samples)
        .map(|i| if i % 40 < 20 { level(i) } else { -level(i) })
        .collect()
}
/// Hiss of one loudness, from a small generator that is the same in every run
fn hiss(samples: usize, level: i64) -> Vec<i16> {
    let mut seed = 7u64;
    let next = |_| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as i64 % (2 * level + 1) - level) as i16
    };
    (0..samples).map(next).collect()
}
#[test]
fn a_steady_noise_is_nobody_speaking() {
    for level in [200, 1000, 8000] {
        assert!(speechless(&hiss(RATE * 2, level), "you"), "{level}");
    }
    let hum: Vec<i16> = (0..RATE).map(|i| if i % 320 < 160 { 900 } else { -900 }).collect();
    assert!(speechless(&hum, "Thank you."));
    // Speech in a noise nearly as loud, and a word too short to judge
    let mut both = tone(RATE * 2, 3000);
    both.iter_mut().zip(hiss(RATE * 2, 2500)).for_each(|(s, n)| *s += n);
    assert!(!speechless(&both, "Turn left") && !speechless(&hiss(RATE / 4, 1000), "No"));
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
/// The user is asked to say it again only when there was speech; noise says nothing
#[test]
fn noise_is_told_apart_from_speech_that_could_not_be_read() {
    let second = tone(RATE, 3000);
    for text in ["", "[Music]", "♪♪"] {
        assert!(speechless(&second, text) && !garbled(&second, text), "{text}");
    }
    let stuck = "so ".repeat(60);
    assert!(garbled(&second, &stuck) && !speechless(&second, &stuck));
}
