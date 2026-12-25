//! Where a spoken piece may end while a line is still being written.

use unicode_segmentation::UnicodeSegmentation;

/// Letters and digits a piece has at least: shorter ones are spoken with the next, a voice reads a
/// single word badly
pub(super) const LEAST: usize = 12;
/// A script without spaces between words may have no sentence marks either (Thai, Lao). After this
/// many characters its text is cut at a space, where such scripts separate phrases
const LONG: usize = 120;
/// The same without any space: cut at the last character boundary
const LONGEST: usize = 400;
/// Letters and digits per space above which words are not separated by spaces
const DENSE: usize = 12;

/// Bytes at the start of an unfinished line that read the same whatever follows: without its last word,
/// which may be an address or a mark that goes on, and without a link or a tag that is still open
pub(super) fn settled(line: &str) -> usize {
    let mut known = line;
    loop {
        let end = open(known).unwrap_or(known.len());
        let next = known[..end].trim_end_matches(|c: char| c.is_ascii_graphic());
        // Without its last word a link may be open again
        if next.len() == known.len() {
            return known.len();
        }
        known = next;
    }
}
/// Where the first link or tag begins that does not end in `line`
fn open(line: &str) -> Option<usize> {
    let found = line.char_indices().find(|&(at, c)| match c {
        '[' => {
            let Some((_, rest)) = line[at + 1..].split_once(']') else {
                return true;
            };
            match rest.chars().next() {
                None => true,
                Some('(') => !rest.contains(')'),
                Some('[') => !rest.contains(']'),
                Some(_) => false,
            }
        }
        '<' => {
            let rest = &line[at + 1..];
            let tag = |c: char| c.is_ascii_alphabetic() || c == '/';
            rest.is_empty() || (rest.starts_with(tag) && !rest.contains('>'))
        }
        _ => false,
    });
    found.map(|(at, _)| at)
}
/// The end of the last part of a sentence that is followed by a pause and has enough letters, with the space
/// after it. Only a mark that a space follows counts: "1,000" and "10:30" go on
pub(super) fn pause(text: &str) -> Option<usize> {
    let mark = |c: char| matches!(c, ',' | ';' | ':' | '،' | '؛' | '、' | '，' | '；' | '：');
    let wide = |c: char| matches!(c, '、' | '，' | '；' | '：');
    let ends = text.char_indices().filter(|&(at, c)| {
        let after = &text[at + c.len_utf8()..];
        mark(c) && (after.starts_with(char::is_whitespace) || (wide(c) && !after.is_empty()))
    });
    let end = ends.last().map(|(at, c)| at + c.len_utf8())?;
    let letters = text[..end].chars().filter(|c| c.is_alphanumeric()).count();
    let space = text[end..].len() - text[end..].trim_start().len();
    (letters >= LEAST).then_some(end + space)
}
/// Whether the full stop at the end of `text` probably belongs to a short form ("Dr.", "e.g.", "3."): the
/// word is very short, starts with a capital and is short, or has a full stop inside. A sentence that
/// ends in such a word is spoken with the next one. No list of words: this holds in every language.
pub(super) fn abbreviated(text: &str) -> bool {
    let text = text.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '.');
    let Some(text) = text.strip_suffix('.') else {
        return false;
    };
    if text.ends_with('.') {
        return false; // three dots
    }
    let word = text
        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '"' | '“' | '«'))
        .next();
    let word = word.unwrap_or_default();
    let letters = word.chars().filter(|c| c.is_alphanumeric()).count();
    let capital = word.starts_with(char::is_uppercase);
    letters > 0 && (letters <= if capital { 4 } else { 2 } || word.contains('.'))
}
/// Where to cut a long text whose script puts no spaces between words. It looks at the characters in
/// their order, so the place is the same for a text that is still growing
pub(super) fn dense(text: &str) -> Option<usize> {
    let (mut letters, mut words, mut inside, mut space) = (0, 0, false, None);
    let mut limit = text.len();
    for (n, (at, c)) in text.char_indices().enumerate() {
        if n == LONGEST {
            limit = at;
        }
        if n >= LONG && letters > DENSE * words {
            if space.is_some() {
                return space;
            }
            // The characters after the limit tell whether a word or a letter ends there
            if n >= LONGEST + 8 {
                let words = text[..at].split_word_bound_indices();
                let ends = words.map(|(at, w)| at + w.len());
                return ends.take_while(|&end| end <= limit).last();
            }
        }
        if c.is_whitespace() {
            inside = false;
            if letters >= LEAST {
                space = Some(at + c.len_utf8());
            }
        } else {
            words += usize::from(!inside);
            inside = true;
            letters += usize::from(c.is_alphanumeric());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_form_is_known_by_its_shape() {
        for short in [
            "meet Dr.",
            "e.g.",
            "at 5 p.m.",
            "am 3.",
            "ул.",
            "डॉ.",
            "(Prof.",
            "U.S.",
        ] {
            assert!(abbreviated(short), "{short}");
        }
        for end in [
            "It is noon.",
            "Is it?",
            "यह है।",
            "in 2019.",
            "Wait...",
            "He agreed.)",
            "",
        ] {
            assert!(!abbreviated(end), "{end}");
        }
    }
    #[test]
    fn a_pause_needs_a_mark_a_space_and_enough_letters() {
        for (text, said) in [
            ("Paris is lovely, and so ", Some("Paris is lovely,")),
            ("जयपुर बहुत सुंदर शहर है, और ", Some("जयपुर बहुत सुंदर शहर है,")),
            ("巴黎是一座非常美丽而且古老的城市，那里", Some("巴黎是一座非常美丽而且古老的城市，")),
            ("Well, it ", None),
            ("It costs 1,000 rupees at 10:30 ", None),
            ("Paris is lovely,", None),
        ] {
            assert_eq!(pause(text).map(|end| text[..end].trim_end()), said, "{text}");
        }
    }
    #[test]
    fn an_open_link_mark_or_address_is_not_settled() {
        for (line, known) in [
            ("one two", "one "),
            ("see [the page", "see "),
            ("see [the page](x. ", "see "),
            ("see [the page](x) and", "see [the page](x) "),
            ("a ![big chart](a.png)", "a "),
            ("a <b title=\"x ", "a "),
            ("a < b and", "a < b "),
            ("请看https://x.te", "请看"),
        ] {
            assert_eq!(&line[..settled(line)], known, "{line}");
        }
    }
}
