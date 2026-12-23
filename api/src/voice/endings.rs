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
/// Where to cut a long text whose script puts no spaces between words
pub(super) fn dense(text: &str) -> Option<usize> {
    let (limit, _) = text.char_indices().nth(LONG)?;
    let letters = text.chars().filter(|c| c.is_alphanumeric()).count();
    if letters <= DENSE * text.split_whitespace().count() {
        return None;
    }
    let ends = |to: usize| text[..to].char_indices().filter(|(_, c)| c.is_whitespace());
    let space = |to: usize| ends(to).last().map(|(at, c)| at + c.len_utf8());
    let enough =
        |end: &usize| text[..*end].chars().filter(|c| c.is_alphanumeric()).count() >= LEAST;
    space(limit)
        .filter(enough)
        .or_else(|| space(text.len()).filter(enough))
        .or_else(|| {
            let (limit, _) = text.char_indices().nth(LONGEST)?;
            let words = text.split_word_bound_indices().map(|(at, w)| at + w.len());
            words.take_while(|&end| end <= limit).last()
        })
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
