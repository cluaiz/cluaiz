//! Speech identifier syntax and lookup against the selected transcription package.
use icu_locale_core::{subtags::Language, LanguageIdentifier};

/// Preserve caller spelling, including legacy underscore separators. Bound parsing work
/// before allocating for variants. Language, script, region and variants belong here,
/// while locale preferences such as calendars do not select a speech language.
pub(crate) fn valid_tag(tag: &str) -> bool {
    identifier(tag).is_some()
}

pub(crate) struct Identifier {
    pub id: LanguageIdentifier,
    /// The language an extended one is written under: `zh` for `zh-yue`, whose own language is `yue`
    pub within: Option<Language>,
}

/// The parts of a tag, or `None` when it is not a language tag
pub(crate) fn identifier(tag: &str) -> Option<Identifier> {
    const MAX_TAG_BYTES: usize = 255;
    if tag.len() > MAX_TAG_BYTES {
        return None;
    }
    let (tag, extended) = without_extlangs(&tag.replace('_', "-"));
    let mut id = LanguageIdentifier::try_from_str(&tag).ok()?;
    let own = extended.and_then(|e| Language::try_from_str(&e).ok());
    let within = own.map(|own| std::mem::replace(&mut id.language, own));
    Some(Identifier { id, within })
}

/// BCP 47 lets up to three 3-letter subtags follow a 2 or 3-letter language (`zh-yue`,
/// `zh-cmn-Hans`). The parser knows only the form without them; the last one is returned beside it.
fn without_extlangs(tag: &str) -> (String, Option<String>) {
    let letters = |part: &str, sizes: std::ops::RangeInclusive<usize>| {
        sizes.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphabetic())
    };
    let mut parts: Vec<&str> = tag.split('-').collect();
    let mut extended = None;
    if letters(parts[0], 2..=3) {
        let extra = parts[1..].iter().take(3).take_while(|p| letters(p, 3..=3)).count();
        extended = parts.drain(1..1 + extra).last().map(str::to_owned);
    }
    (parts.join("-"), extended)
}

/// Letters a request's `language` and each entry of `languages` may have when they are no known tag
pub(super) const SPEECH_LETTERS: usize = 12;
pub(super) const SPEAKER_LETTERS: usize = 5;

/// What a request may name: a language tag, or anything of `letters` letters at most that requests
/// could name before tags were checked. The model decides whether it knows it.
pub(super) fn accepted_tag(tag: &str, letters: usize) -> bool {
    let plain = |c: char| c.is_ascii_alphabetic() || c == '-' || c == '_';
    valid_tag(tag) || ((2..=letters).contains(&tag.len()) && tag.chars().all(plain))
}

/// Prefer the package spelling of the full identifier. Some tokenizers expose
/// only a primary language. Never substitute another script or region.
pub(super) fn transcription_tag<'a>(requested: &str, known: &'a [String]) -> Option<&'a str> {
    let exact = requested.replace('_', "-");
    let primary = exact.split('-').next()?;
    known
        .iter()
        .find(|code| code.replace('_', "-").eq_ignore_ascii_case(&exact))
        .or_else(|| known.iter().find(|code| code.eq_ignore_ascii_case(primary)))
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcription_uses_only_declared_identifiers() {
        let known = ["sr", "sr_Latn", "es", "zh-Hans"].map(String::from);
        assert_eq!(transcription_tag("SR-latn", &known), Some("sr_Latn"));
        assert_eq!(transcription_tag("es-419", &known), Some("es"));
        assert_eq!(transcription_tag("zh-Hant", &known), None);
        assert_eq!(transcription_tag("zh", &known), None);
        assert_eq!(transcription_tag("fi", &[]), None);
    }

    #[test]
    fn accepts_languages_scripts_regions_and_variants() {
        for tag in [
            "sw",
            "fil",
            "es-419",
            "zh-Hant",
            "sr_Latn_RS",
            "az-Arab-IR",
            "pt_BR",
            "ca-ES-valencia",
            "sl-rozaj-biske-1994",
            "yue-Hant-HK",
            "zh-yue",
            "zh-cmn-Hans",
        ] {
            assert!(valid_tag(tag), "{tag}");
        }
    }

    #[test]
    fn every_tag_accepted_before_is_still_accepted() {
        for tag in ["zh-yue", "zh-cmn-Hans", "zh_yue", "ar-arz-EG", "yue"] {
            assert!(accepted_tag(tag, SPEECH_LETTERS), "{tag}");
        }
        // Not a language, and accepted by the letters-only check requests had before
        assert!(accepted_tag("auto", SPEAKER_LETTERS));
        assert!(!accepted_tag("not a code!", SPEECH_LETTERS));
        assert!(!accepted_tag("fr--CA", SPEAKER_LETTERS));
        let known = ["zh"].map(String::from);
        assert_eq!(transcription_tag("zh-cmn-Hans", &known), Some("zh"));
    }

    #[test]
    fn rejects_malformed_or_non_language_input() {
        for tag in [
            "",
            " ",
            "a",
            "99",
            "es--419",
            "zh-",
            "en_US_",
            "en/US",
            "en\0GB",
            "en-abc123456",
            "de-u-ca-gregory",
            "fr  ",
            "___",
            "🌍",
            "es-42",
        ] {
            assert!(!valid_tag(tag), "{tag:?}");
        }
    }

    #[test]
    fn limits_bytes_even_for_syntactically_valid_variants() {
        let mut tag = String::from("en-1234-5678");
        for n in 0..27 {
            tag.push_str(&format!("-v{n:07}"));
        }
        assert_eq!(tag.len(), 255);
        assert!(valid_tag(&tag));

        // Use a longer variant instead of relying on a registered language name.
        let longer = tag.replacen("1234", "1234k", 1);
        assert_eq!(longer.len(), 256);
        assert!(LanguageIdentifier::try_from_str(&longer).is_ok());
        assert!(!valid_tag(&longer));
    }
}
