use super::spoken::{opening, spoken};
fn says(answer: &str, voice: &str) {
    assert_eq!(spoken(answer).as_deref(), Some(voice), "{answer}");
}
#[test]
fn tables_code_and_rules_are_left_to_the_screen() {
    says(
        "Two rows:\n\n| a | b |\n|---|:-:|\n| 1 | 2 |\n| 3 | 4 |\n\nDone.",
        "Two rows:\nDone.",
    );
    says("a | b\n--- | ---\n1 | 2\nEnd", "End");
    says("Run it:\n```sh\nls | wc\n```\n---\nThen stop.", "Run it:\nThen stop.");
    says("Cut off:\n~~~\nlet x", "Cut off:");
    says("Yes | no is fine.", "Yes | no is fine.");
    for silent in ["", "```\nls\n```", "|a|b|\n|-|-|\n|1|2|", "https://x.test", "***"] {
        assert_eq!(spoken(silent), None, "{silent}");
    }
}
#[test]
fn links_are_said_by_their_text() {
    says("See [the page](https://x.test/a?b=c).", "See the page.");
    says("See [the page][1].\n\n[1]: https://x.test/a", "See the page.");
    says("![A chart](a.png) Read https://x.test/a, then go.", "A chart Read , then go.");
    says("At <https://x.test> or www.x.test now", "At or now");
    says("[**Bold** page](x) and [note] stay", "Bold page and [note] stay");
}
#[test]
fn marks_go_and_text_stays() {
    says("## Result\n> **Two** _new_ rows, `a.rs`", "Result\nTwo new rows, a.rs");
    says("- [x] first\n* second\n1. third", "first\nsecond\n1. third");
    says("~~old~~ new<br>line", "old newline");
    says("2 * 3 = 6, 2**3 = 8, a < b and c > d", "2 * 3 = 6, 2**3 = 8, a < b and c > d");
    says("keep snake_case and #1 and -5", "keep snake_case and #1 and -5");
    says("**नमस्ते**, यह ठीक है।", "नमस्ते, यह ठीक है।");
    says("**重要**です。", "重要です。");
}
#[test]
fn text_beside_an_address_a_fence_or_a_bracket_is_not_lost() {
    says("请看https://example.com。然后运行它。", "请看。然后运行它。");
    says("देखें https://example.com/a। फिर चलाएँ।", "देखें । फिर चलाएँ।");
    says("```cargo run``` starts it.\nThen wait.", "cargo run starts it.\nThen wait.");
    says("````\n```\nhidden\n````\nShown.", "Shown.");
    says("{x <y and z> w}", "{x <y and z> w}");
    says("Awww. That is sweet.", "Awww. That is sweet.");
    says("www. is a prefix", "www. is a prefix");
    says("a <a href=\"x\">link</a> <br/> end", "a link end");
}
#[test]
fn a_long_answer_is_spoken_up_to_the_end_of_a_sentence() {
    let hindi = "यह पहला वाक्य है। यह दूसरा वाक्य है। ".repeat(60);
    assert!(hindi.len() > 4096 && hindi.chars().count() < 4096);
    assert_eq!(opening(&hindi, 4096), hindi);
    for (text, max, start) in [
        ("One is here. Two is here. Three.", 27, "One is here. Two is here."),
        ("यह एक है। यह दो है। यह तीन है।", 21, "यह एक है। यह दो है।"),
        ("这是一。这是二。这是三。", 9, "这是一。这是二。"),
        ("هل هذا واحد؟ نعم هذا اثنان. ثلاثة", 14, "هل هذا واحد؟"),
        ("one two three four", 9, "one two"),
        ("abcdefgh", 3, "abc"),
    ] {
        assert_eq!(opening(text, max), start, "{text}");
        assert!(start.chars().count() <= max);
    }
}
