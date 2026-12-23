use super::sentences::{Piece, Sentences};
use super::spoken::spoken;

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
fn sentences_end_in_every_script() {
    says("यह पहला वाक्य है। यह दूसरा वाक्य है।", &["यह पहला वाक्य है।", "यह दूसरा वाक्य है।"]);
    says(
        "今天的天气非常好，适合出门。我们一起去公园散步好不好？当然可以，没有问题，走吧！",
        &["今天的天气非常好，适合出门。", "我们一起去公园散步好不好？", "当然可以，没有问题，走吧！"],
    );
    says("هل تريد أن تذهب الآن؟ نعم أريد أن أذهب.", &["هل تريد أن تذهب الآن؟", "نعم أريد أن أذهب."]);
    says("ဒီနေ့ ရာသီဥတု အရမ်းကောင်းပါတယ်။ လမ်းလျှောက်ထွက်ကြမယ်ဗျာ။", &["ဒီနေ့ ရာသီဥတု အရမ်းကောင်းပါတယ်။", "လမ်းလျှောက်ထွက်ကြမယ်ဗျာ။"]);
    says("It is about noon! Shall we have lunch? Of course we shall.", &["It is about noon!", "Shall we have lunch?", "Of course we shall."]);
}
#[test]
fn a_script_without_marks_is_cut_at_its_spaces() {
    let phrase = "วันนี้อากาศดีมากเหมาะกับการเดินเล่น";
    let answer = [phrase; 12].join(" ");
    let pieces = cut(&answer, 2);
    assert!(pieces.len() >= 3, "{pieces:?}");
    for piece in &pieces {
        assert!(piece.said.split(' ').all(|p| p == phrase), "cut inside a phrase: {}", piece.said);
        assert!(piece.said.chars().count() <= 120, "{}", piece.said);
    }
    // Nothing to cut at: later, and never inside a letter with its vowel and tone
    let answer = phrase.repeat(30);
    let pieces = cut(&answer, 2);
    assert!(pieces.len() >= 2 && pieces.iter().all(|p| p.said.chars().count() <= 400));
    assert_eq!(pieces.iter().map(|p| p.said.as_str()).collect::<String>(), answer);
    // Words with spaces wait for the end of their sentence, however long it is
    let long = format!("{} end.", "several words follow each other ".repeat(20).trim());
    says(&format!("{long} Then another one."), &[&long, "Then another one."]);
}
#[test]
fn short_forms_and_numbers_are_not_cut() {
    for whole in [
        "Please go and meet Dr. Rao at the office tomorrow.",
        "The report by Prof. Anna Meyer is on Fig. 12 of it.",
        "It costs 3.5 million euros, i.e. Peter pays 1.250,75 of it.",
        "We will arrive at 5 p.m. Berlin time, not earlier.",
        "Der Termin ist am 3. Oktober um zehn Uhr in Berlin.",
        "Он живёт на ул. Ленина в большом старом доме.",
        "कृपया कल कार्यालय में डॉ. राव से मिलें।",
        "The version is 1.2.3 and the site is example.com today.",
    ] {
        says(whole, &[whole]);
    }
}
#[test]
fn short_sentences_are_spoken_together() {
    says("Yes. No. It is a good question.", &["Yes. No. It is a good question."]);
    says("Milk\nEggs\nBread and butter\nTea", &["Milk\nEggs\nBread and butter", "Tea"]);
    says("Yes.", &["Yes."]);
}
#[test]
fn a_piece_waits_until_nothing_can_change_it() {
    let mut s = Sentences::default();
    assert_eq!(s.push("The answer to it is 3. "), []);
    assert_eq!(s.push("5 or "), [], "the next word goes on");
    assert_eq!(s.push("so.\nHere is another line to read. Next"), [
        Piece { written: "The answer to it is 3. 5 or so.\n".into(), said: "The answer to it is 3. 5 or so.".into() },
    ]);
    assert_eq!(s.push(" one"), [Piece { written: "Here is another line to read. ".into(), said: "Here is another line to read.".into() }]);
}
#[test]
fn code_tables_and_links_in_pieces_stay_on_the_screen() {
    says("Run this command now:\n```sh\nls | wc. Then it ends. Yes\n```\nAfter that it is done.", &["Run this command now:", "After that it is done."]);
    says("Here are the two rows:\n\n| a. B | b |\n|---|:-:|\n| One is. Two is | 2 |\n\nThat was all of it.", &["Here are the two rows:", "That was all of it."]);
    says("Read [the first page. And more](https://x.test/a. B) of the book. Then https://x.test/One.Two is next.", &["Read the first page.", "And more of the book.", "Then is next."]);
    says("**This is an important point.** _This one is not so important._ `Ls` lists all files.", &["This is an important point.", "This one is not so important.", "Ls lists all files."]);
    says("```\nlet a = 1. Then b\n```", &[]);
    says("Cut off in a block:\n~~~\nlet x = 1. Then", &["Cut off in a block:"]);
}
/// Every text of the tests of `spoken`, and mixed ones: the pieces say the same as the whole answer
#[test]
fn pieces_say_what_the_whole_answer_says() {
    let plain = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (_, from) = include_str!("spoken_tests.rs").split_once('"').unwrap();
    let quoted = from.split('"').step_by(2).map(|t| t.replace("\\n", "\n"));
    let mixed = [
        "## Result. Here it is\n> **Two** _new_ rows. See `a.rs` and ![A chart. Big](a.png). Done\r\n\r\n- [x] first thing. Then more\n* second\n1. third",
        "a | b\n--- | ---\n1 | 2\nThe end of it. Really | truly\nno table here. But text\n```\nx | y\n",
        "2 * 3 = 6. Now 2**3 = 8, a < b and c > d. {x <y and z> w} Then <b>bold. Text</b> here.",
        "[1]: https://x.test/a. B\n[note] this stays. Then [an open one. Never closed\nNext [line](x) is fine. Right.",
        "请看https://example.com。然后运行它，看看会发生什么事情。最后：完成。",
        "Wait... What is this? \"It is fine.\" She said so. (He agreed.) OK",
    ];
    let mut seen = 0;
    for answer in quoted.chain(mixed.map(String::from)) {
        let whole = plain(&spoken(&answer).unwrap_or_default());
        for step in 1..=answer.chars().count().min(40) {
            let pieces = cut(&answer, step);
            let said: String = pieces.iter().map(|p| p.said.as_str()).collect();
            assert_eq!(plain(&said), whole, "{step}: {answer}");
            let written: String = pieces.iter().map(|p| p.written.as_str()).collect();
            assert!(answer.starts_with(&written), "{step}: {written} of {answer}");
            seen += 1;
        }
    }
    assert!(seen > 1000, "{seen}");
}
#[test]
fn a_long_answer_costs_little() {
    let from = std::time::Instant::now();
    assert_eq!(cut(&"a".repeat(1 << 20), 4).len(), 1);
    assert_eq!(cut(&"word ".repeat(5_000), 5).len(), 1);
    assert!(from.elapsed().as_secs() < 60, "{:?}", from.elapsed());
}
