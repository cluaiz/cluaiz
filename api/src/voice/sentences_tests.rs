use super::sentences::{Piece, Sentences};

/// The pieces of an answer that arrives `step` characters at a time
fn cut(answer: &str, step: usize) -> Vec<Piece> {
    let (letters, mut s): (Vec<char>, _) = (answer.chars().collect(), Sentences::default());
    let mut out = Vec::new();
    for part in letters.chunks(step) {
        out.extend(s.push(&part.iter().collect::<String>()));
    }
    out.extend(s.finish());
    out
}
#[track_caller]
fn says(answer: &str, voice: &[&str]) {
    for step in [1, 3, 7, usize::MAX] {
        let pieces = cut(answer, step);
        let said: Vec<_> = pieces.iter().map(|p| p.said.as_str()).collect();
        assert_eq!(said, voice, "{step} characters at a time: {answer}");
    }
}
#[test]
fn short_lines_are_spoken_together() {
    says("Milk\nEggs\nBread and butter\nTea", &["Milk\nEggs\nBread and butter", "Tea"]);
    says("Yes.", &["Yes."]);
}
#[test]
fn code_and_tables_in_pieces_stay_on_the_screen() {
    says("Run this command now:\n```sh\nls | wc. Then it ends. Yes\n```\nAfter that it is done.", &["Run this command now:", "After that it is done."]);
    says("Here are the two rows:\n\n| a. B | b |\n|---|:-:|\n| One is. Two is | 2 |\n\nThat was all of it.", &["Here are the two rows:", "That was all of it."]);
    says("```\nlet a = 1. Then b\n```", &[]);
}
