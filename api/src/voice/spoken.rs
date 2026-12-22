//! The part of a written answer that is read aloud. Markup is recognised by its Markdown syntax,
//! so the rules hold for every language. The written answer in the chat stays complete.

/// `None` when nothing is left to say, for example an answer that is only code or a table.
pub fn spoken(answer: &str) -> Option<String> {
    let lines: Vec<&str> = answer.lines().collect();
    let (mut out, mut fence, mut table) = (Vec::new(), None, false);
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if let Some(mark) = ["```", "~~~"].into_iter().find(|m| line.starts_with(m)) {
            match fence {
                None => fence = Some(mark),
                Some(open) if open == mark => fence = None,
                Some(_) => {}
            }
            continue;
        }
        table = line.contains('|') && (table || lines.get(i + 1).is_some_and(|l| divider(l)));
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
/// The row under a table's header: `|---|:--:|`
fn divider(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && line.trim().chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}
fn rule(line: &str) -> bool {
    line.len() >= 3 && ['-', '*', '_', '='].iter().any(|r| line.chars().all(|c| c == *r))
}
/// `[1]: https://...`, the target of a link written elsewhere
fn definition(line: &str) -> bool {
    line.starts_with('[') && line.split_once("]:").is_some_and(|(_, to)| url(to.trim()) > 0)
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
/// Bytes of the web address at the start of `text`, without the sentence's own punctuation
fn url(text: &str) -> usize {
    if !["https://", "http://", "www."].iter().any(|p| text.starts_with(p)) {
        return 0;
    }
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | ')' | ']'))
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
    let (mut out, mut at) = (String::new(), 0);
    while let Some(c) = line[at..].chars().next() {
        let (rest, before) = (&line[at..], line[..at].chars().next_back());
        let picture = rest.strip_prefix('!').and_then(link).map(|(t, n)| (t, n + 1));
        if let Some((label, bytes)) = picture.or_else(|| link(rest)) {
            out.push_str(&inline(label));
            at += bytes;
        } else if url(rest) > 0 {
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
    out
}
/// `<b>`, `</b>`, `<https://...>`; a lone `<` before a space or a number is text
fn tag(rest: &str) -> Option<usize> {
    let next = rest.strip_prefix('<')?.chars().next()?;
    (next.is_ascii_alphabetic() || next == '/').then(|| rest.find('>').map(|end| end + 1))?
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
