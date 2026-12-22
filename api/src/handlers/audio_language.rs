//! Speech identifier syntax and lookup against the selected transcription package.
use icu_locale_core::LanguageIdentifier;

/// Preserve caller spelling, including legacy underscore separators. Bound parsing work
/// before allocating for variants. Language, script, region and variants belong here,
/// while locale preferences such as calendars do not select a speech language.
pub(crate) fn valid_tag(tag: &str) -> bool {
    const MAX_TAG_BYTES: usize = 255;
    if tag.len() > MAX_TAG_BYTES {
        return false;
    }
    if tag.contains('_') {
        return LanguageIdentifier::try_from_str(&tag.replace('_', "-")).is_ok();
    }
    LanguageIdentifier::try_from_str(tag).is_ok()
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
        ] {
            assert!(valid_tag(tag), "{tag}");
        }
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
