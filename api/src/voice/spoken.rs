//! The part of a written answer that is read aloud. Markup is recognised by its Markdown syntax,
//! so the rules hold for every language. The written answer in the chat stays complete.

use unicode_segmentation::UnicodeSegmentation;

/// `None` when nothing is left to say, for example an answer that is only code or a table.
pub fn spoken(answer: &str) -> Option<String> {
    let lines: Vec<&str> = answer.lines().collect();
    let (mut out, mut fence, mut table) = (Vec::new(), None, false);
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if let Some((mark, length, rest)) = fence_line(line) {
            match fence {
                None => fence = Some((mark, length)),
                Some((open, least)) if open == mark && length >= least && rest.is_empty() => {
                    fence = None
                }
                Some(_) => {}
            }
            table = false;
            continue;
        }
        let head = !table && lines.get(i + 1).is_some_and(|l| divider(l));
        table = fence.is_none() && line.contains('|') && (table || head);
        if table && head {
            // Sentences before its first `|` are text (`Sentences::head`)
            let text = super::sentences::Sentences::before_table(line);
            if text.chars().any(char::is_alphanumeric) {
                out.push(text);
            }
        }
        if fence.is_some() || table || rule(line) || definition(line) {
            continue;
        }
        let text = inline(block(line));
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.chars().any(char::is_alphanumeric) {
            out.push(text);
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}
/// The mark, its length and the rest of a line that opens or closes a code block. A line with more
/// backticks after the mark is code inside a sentence (```` ```ls``` ````), as in CommonMark.
pub(super) fn fence_line(line: &str) -> Option<(char, usize, &str)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = line.trim_start_matches(mark);
    let length = line.len() - rest.len();
    (length >= 3 && !(mark == '`' && rest.contains('`'))).then_some((mark, length, rest.trim()))
}
/// The row under a table's header: `|---|:--:|`
pub(super) fn divider(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && in_divider(line)
}
/// Whether the start of a line may still become such a row
pub(super) fn in_divider(line: &str) -> bool {
    line.trim().chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}
pub(super) fn rule(line: &str) -> bool {
    line.len() >= 3 && ['-', '*', '_', '='].iter().any(|r| line.chars().all(|c| c == *r))
}
/// `[1]: https://...`, the target of a link written elsewhere
pub(super) fn definition(line: &str) -> bool {
    line.starts_with('[') && line.split_once("]:").is_some_and(|(_, to)| url(to.trim()) > 0)
}
/// The part of a line that holds its text
pub(super) fn line_text(line: &str) -> &str {
    block(line.trim())
}
/// A line without its heading, quote, bullet and checkbox marks
fn block(mut line: &str) -> &str {
    while let Some(rest) = line.strip_prefix('>') {
        line = rest.trim_start();
    }
    let heading = line.trim_start_matches('#');
    if heading.len() < line.len() && heading.starts_with(' ') {
        return heading.trim();
    }
    for bullet in ["- ", "* ", "+ "] {
        line = line.strip_prefix(bullet).unwrap_or(line);
    }
    for checkbox in ["[ ] ", "[x] ", "[X] "] {
        line = line.strip_prefix(checkbox).unwrap_or(line);
    }
    line
}
/// Bytes of the web address at the start of `text`, without the sentence's own punctuation. An
/// address is ASCII (RFC 3986), so it ends where the text of another script goes on without a space.
fn url(text: &str) -> usize {
    let host = ["https://", "http://", "www."].iter().find_map(|p| text.strip_prefix(p));
    if !host.is_some_and(|h| h.starts_with(|c: char| c.is_ascii_alphanumeric())) {
        return 0;
    }
    let end = text
        .find(|c: char| !c.is_ascii_graphic() || matches!(c, '<' | '>' | '"' | ')' | ']'))
        .unwrap_or(text.len());
    text[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_']).len()
}
/// `[text](address)` or `[text][name]` at the start of `text`: the text, and the bytes it covers
fn link(text: &str) -> Option<(&str, usize)> {
    let (label, rest) = text.strip_prefix('[')?.split_once(']')?;
    let close = match rest.chars().next()? {
        '(' => ')',
        '[' => ']',
        _ => return None,
    };
    let end = rest[1..].find(close)? + 2;
    Some((label, label.len() + 2 + end))
}
fn inline(line: &str) -> String {
    walk(line, usize::MAX).0
}
/// The spoken text of a line up to `until` bytes of it, and how far that is in `line`
pub(super) fn walk(line: &str, until: usize) -> (String, usize) {
    let (mut out, mut at) = (String::new(), 0);
    while let Some(c) = line[at..].chars().next().filter(|_| out.len() < until) {
        let (rest, before) = (&line[at..], line[..at].chars().next_back());
        let picture = rest.strip_prefix('!').and_then(link).map(|(t, n)| (t, n + 1));
        if let Some((label, bytes)) = picture.or_else(|| link(rest)) {
            out.push_str(&inline(label));
            at += bytes;
        } else if !before.is_some_and(|b| b.is_ascii_alphanumeric()) && url(rest) > 0 {
            at += url(rest);
        } else if let Some(bytes) = tag(rest) {
            at += bytes;
        } else if matches!(c, '*' | '_' | '~' | '`') {
            let run = rest.len() - rest.trim_start_matches(c).len();
            let after = rest[run..].chars().next();
            if !mark(c, run, before, after) {
                out.push_str(&rest[..run]);
            }
            at += run;
        } else {
            out.push(c);
            at += c.len_utf8();
        }
    }
    (out, at)
}
/// `<b>`, `</b>`, `<br/>`, `<a href="x">`, `<https://...>`. Words between two signs (`<y and z>`) are text.
fn tag(rest: &str) -> Option<usize> {
    let inside = &rest[1..rest.starts_with('<').then(|| rest.find('>'))??];
    let name = inside.trim_matches('/');
    let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
    let named = inside.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
    let attributes = inside.contains('=') && inside.contains(' ');
    let known = named && (plain || attributes || (url(inside) > 0 && !inside.contains(' ')));
    known.then_some(inside.len() + 2)
}
/// Whether a run of `c` is emphasis, and not a product (`2 * 3`) or a name (`snake_case`)
fn mark(c: char, run: usize, before: Option<char>, after: Option<char>) -> bool {
    let is = |side: Option<char>, f: fn(char) -> bool| side.is_some_and(f);
    let spaced = !is(before, |b| !b.is_whitespace()) && !is(after, |a| !a.is_whitespace());
    let joined = is(before, char::is_alphanumeric) && is(after, char::is_alphanumeric);
    let numbers = is(before, char::is_numeric) && is(after, char::is_numeric);
    match c {
        '`' => true,
        '~' => run >= 2,
        '_' => !spaced && !joined,
        _ => !spaced && !numbers && (run >= 2 || !joined),
    }
}
/// The start of `text` with at most `max` characters, up to the end of a sentence in any script
/// (Unicode UAX 29). A first sentence longer than that ends after a word instead.
pub fn opening(text: &str, max: usize) -> &str {
    let Some((limit, _)) = text.char_indices().nth(max) else {
        return text;
    };
    let last = |ends: &mut dyn Iterator<Item = usize>| ends.take_while(|&end| end <= limit).last();
    let sentences = text.split_sentence_bound_indices().map(|(at, part)| at + part.len());
    let words = text.split_word_bound_indices().map(|(at, part)| at + part.len());
    let end = last(&mut { sentences }).or_else(|| last(&mut { words })).unwrap_or(limit);
    text[..end].trim_end()
}
