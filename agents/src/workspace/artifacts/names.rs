//! Titles, extensions and file names. A title comes from a model or a page, so it never decides a
//! path: a name made here is one plain component that Windows, Linux and macOS accept.

use super::Kind;
use crate::workspace::sources::hidden;

const TITLE_CHARS: usize = 200;
/// Short enough that `<home>/workspace/.artifact/<id>/<name>.<ext>` fits Windows' 260 characters, and the
/// bytes fit the 255 of one name on Linux in any script
const NAME_CHARS: usize = 60;
const NAME_BYTES: usize = 180;
const EXTENSION_CHARS: usize = 10;
pub(super) const RECORD: &str = "artifact.json";

/// One line without invisible characters; a longer one is cut, because a save must not fail on it
pub(super) fn title(text: &str) -> Option<String> {
    let plain: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !hidden(*c)).collect();
    let line: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(TITLE_CHARS).collect();
    (!line.is_empty()).then_some(line)
}

/// `Md` → `md`; None for anything but 1 to 10 ASCII letters and digits
pub(super) fn extension(text: &str) -> Option<String> {
    let fits = (1..=EXTENSION_CHARS).contains(&text.len()) && text.chars().all(|c| c.is_ascii_alphanumeric());
    fits.then(|| text.to_ascii_lowercase())
}

/// Ids rise with time, also within one millisecond: a list orders items of the same time by their id
pub(super) fn new_id() -> String {
    format!("a_{}", uuid::Uuid::now_v7().simple())
}

/// Whether a folder has the name of an item. Another one is not the Engine's, and an id a client sends is
/// no path
pub(super) fn is_id(name: &str) -> bool {
    name.strip_prefix("a_").is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// The file name of a title, without an extension
pub(super) fn name(title: &str, kind: Kind) -> String {
    let mut name = String::new();
    for c in title.chars().take(NAME_CHARS) {
        let c = if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '-' } else { c };
        if name.len() + c.len_utf8() > NAME_BYTES {
            break;
        }
        name.push(c);
    }
    // Windows drops trailing dots and spaces; a leading dot hides a folder
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        return kind.name().to_string();
    }
    if reserved(name) || name.to_ascii_lowercase().starts_with(RECORD) || name.eq_ignore_ascii_case("artifact") {
        return format!("_{name}");
    }
    name.to_string()
}

/// A device of Windows (`CON`, `nul.txt`, `COM1`): it cannot be a file there, whatever follows the dot
fn reserved(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let port = base.strip_prefix("COM").or(base.strip_prefix("LPT"));
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || port.is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_rise_in_the_order_they_are_made() {
        let made: Vec<String> = (0..2000).map(|_| new_id()).collect();
        assert!(made.is_sorted() && made.iter().all(|id| is_id(id)));
    }

    #[test]
    fn a_name_is_one_plain_component() {
        for (from, to) in [("..", "page"), ("../../x", "-..-x"), (r"C:\x", "C--x"), ("CON", "_CON"), ("nul.txt", "_nul.txt"), ("com¹", "_com¹"), ("COM10", "COM10"), ("Console", "Console"),
            ("dots. . .", "dots"), ("artifact.json", "_artifact.json"), ("Artifact", "_Artifact"), ("v1.2 notes", "v1.2 notes"), ("रिपोर्ट", "रिपोर्ट")] {
            assert_eq!(name(from, Kind::Page), to, "{from}");
        }
        assert!(name(&"क".repeat(300), Kind::Page).len() <= NAME_BYTES);
        assert!(is_id(&new_id()) && !is_id("a_") && !is_id("../a_") && !is_id(&new_id().to_uppercase()) && !is_id(&format!("{} - Copy", new_id())));
        assert_eq!(title(" a\u{202e}\nb "), Some("a b".into()));
        assert_eq!((title("\u{200b}\n"), extension("MD"), extension("a/b"), extension("क")), (None, Some("md".into()), None, None));
    }
}
