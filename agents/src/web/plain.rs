//! A body that is not a web page, as Markdown in which nothing of it loads an image or is HTML.
use super::writer::{escaped, fenced};

/// `kind` is the content type, without its parameters
pub fn markdown(kind: &str, body: &str) -> String {
    // A lone carriage return ends a line in Markdown too
    let body = body.replace("\r\n", "\n").replace('\r', "\n");
    let body = body.trim_end();
    match kind {
        "text/plain" => lines(body, |line| {
            let text = line.trim_start();
            format!("{}{}", &line[..line.len() - text.len()], escaped(text))
        }),
        "text/markdown" | "text/x-markdown" => {
            let mut open = None;
            lines(body, |line| {
                let mark = fence(line);
                match (open, mark) {
                    (None, Some((sign, count, rest))) if !line.starts_with(' ') && !(sign == '`' && rest.contains('`')) => open = Some((sign, count)),
                    (None, _) => return tamed(line),
                    (Some((sign, count)), Some((same, more, rest))) if sign == same && more >= count && rest.trim().is_empty() => open = None,
                    _ => {}
                }
                line.to_owned()
            })
        }
        _ => fenced(body),
    }
}

fn lines(body: &str, line: impl FnMut(&str) -> String) -> String {
    body.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// The sign, length and rest of a line that may start or end a block of code
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let text = line.trim_start_matches(' ');
    let sign = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = text.trim_start_matches(sign);
    let count = text.len() - rest.len();
    (count >= 3 && line.len() - text.len() <= 3).then_some((sign, count, rest))
}

/// A line of Markdown whose images and HTML are only text. An odd number of backslashes in front of
/// a sign has made it text already
fn tamed(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut slashes = 0;
    let mut rest = line.chars().peekable();
    while let Some(c) = rest.next() {
        let starts = match (c, rest.peek()) {
            ('!', Some('[')) => true,
            ('<', Some(next)) => next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?'),
            _ => false,
        };
        if starts && slashes % 2 == 0 {
            out.push('\\');
        }
        out.push(c);
        slashes = if c == '\\' { slashes + 1 } else { 0 };
    }
    out
}
