use super::capabilities::*;
use serde_json::json;
#[test]
fn voice_may_be_narrower_than_model() {
    let stt = json!({"model":"in","data":["pt","zh","fr"]});
    let mut tts = json!({"model":"out","data":[{"id":"one","language":"pt-BR","default":false},{"id":"two","language":null,"default":false}],
"capabilities":{"languages":["pt-BR","fr","zh-Hans"],"voice_mode":"preset","language_control":"auto","coherent_input":true}});
    let s = inspect(&stt, &tts, ("in", "out"), "one", "PT_br").unwrap();
    assert_eq!(s.recognition, Coverage::PrimaryOnly);
    assert_eq!(s.synthesis, Coverage::Exact);
    assert!(s.coherent_input && !s.explicit_language);
    assert_eq!(
        inspect(&stt, &tts, ("in", "out"), "one", "fr")
            .unwrap()
            .synthesis,
        Coverage::Unsupported
    );
    assert_eq!(
        inspect(&stt, &tts, ("in", "out"), "two", "fr")
            .unwrap()
            .synthesis,
        Coverage::Unknown
    );
    assert_eq!(
        inspect(&stt, &tts, ("in", "out"), "one", "zh-Hant")
            .unwrap()
            .synthesis,
        Coverage::Unsupported
    );
    assert_eq!(
        inspect(&stt, &tts, ("in", "out"), "three", "fr"),
        Err(Error::UnknownVoice)
    );
    assert_eq!(
        inspect(&stt, &tts, ("in", "different"), "one", "fr"),
        Err(Error::WrongModel)
    );
    tts["data"][1]["id"] = json!("one");
    assert_eq!(
        inspect(&stt, &tts, ("in", "out"), "one", "fr"),
        Err(Error::AmbiguousVoice)
    );
}
#[test]
fn empty_inventory_never_implies_universal_coverage() {
    let stt = json!({"model":"s","data":[]});
    let mut tts = json!({"model":"t","data":[{"id":"default","language":null,"default":true}],
"capabilities":{"languages":[],"voice_mode":"embedded","language_control":"explicit","coherent_input":false}});
    for bad in ["en--US", "fr_", "x y"] {
        assert_eq!(
            inspect(&stt, &tts, ("s", "t"), "default", bad),
            Err(Error::InvalidSelection)
        );
        let broken = json!({"model":"s","data":[bad]});
        assert_eq!(
            inspect(&broken, &tts, ("s", "t"), "default", "fr"),
            Err(Error::InvalidCatalogue)
        );
    }
    let result = inspect(&stt, &tts, ("s", "t"), "default", "am").unwrap();
    assert_eq!(result.recognition, Coverage::Unknown);
    assert_eq!(result.synthesis, Coverage::Unknown);
    tts["capabilities"]["languages"] = json!(["am", null]);
    assert_eq!(
        inspect(&stt, &tts, ("s", "t"), "default", "am"),
        Err(Error::InvalidCatalogue)
    );
}
#[test]
fn a_failed_setup_names_the_model_and_the_reason() {
    use crate::voice::failure::Role;
    let stt = json!({"model":"s","data":["en"]});
    let tts = json!({"model":"t","data":[{"id":"v","language":"en","default":false}],
"capabilities":{"languages":["en"],"voice_mode":"preset","language_control":"auto","coherent_input":true}});
    let broken = json!({"model":"s","data":["not a tag"]});
    let bare = json!({"model":"t","data":[{"id":"v"}]});
    for (stt, tts, ids, voice, tag, expected) in [
        (&stt, &tts, ("S", "t"), "v", "en", (Role::Stt, "model_id_differs")),
        (&stt, &tts, ("s", "T"), "v", "en", (Role::Tts, "model_id_differs")),
        (&broken, &tts, ("s", "t"), "v", "en", (Role::Stt, "model_contract_error")),
        (&stt, &bare, ("s", "t"), "v", "en", (Role::Tts, "model_contract_error")),
        (&stt, &tts, ("s", "t"), "w", "en", (Role::Tts, "unknown_voice")),
        (&stt, &tts, ("s", "t"), "v", "x y", (Role::Stt, "invalid_language")),
    ] {
        let error = inspect(stt, tts, ids, voice, tag).unwrap_err();
        assert_eq!(at_fault(&error, stt, ids.0), expected);
    }
}
/// The two models of a call whose voice speaks `voice` and whose recognizer declares `read`
fn heard_and_spoken(tag: &str, read: &[&str], voice: &str) -> Result<Support, Error> {
    let stt = json!({"model":"s","data":read});
    let tts = json!({"model":"t","data":[{"id":"v","language":voice,"default":false}],
"capabilities":{"languages":[voice],"voice_mode":"preset","language_control":"explicit","coherent_input":true}});
    inspect(&stt, &tts, ("s", "t"), "v", tag)
}
#[test]
fn a_language_without_a_region_is_covered_by_any_region_of_it() {
    for (tag, declared) in [("en", "en-us"), ("pt", "pt_BR"), ("es", "es-419"), ("sr-Latn", "sr-Latn-RS"), ("ar", "ar-EG")] {
        let s = heard_and_spoken(tag, &[declared], declared).unwrap();
        for found in [s.recognition, s.synthesis] {
            assert!(!matches!(found, Coverage::Unsupported | Coverage::Exact), "{tag} by {declared}: {found:?}");
        }
    }
}
#[test]
fn another_region_is_covered_but_never_exact() {
    for (tag, declared) in [("en-AU", "en-US"), ("pt-PT", "pt-BR"), ("fr-CA", "fr-FR"), ("zh-Hant-HK", "zh-Hant-TW")] {
        let s = heard_and_spoken(tag, &[declared], declared).unwrap();
        for found in [s.recognition, s.synthesis] {
            assert!(!matches!(found, Coverage::Unsupported | Coverage::Exact), "{tag} by {declared}: {found:?}");
        }
    }
}
#[test]
fn another_script_or_language_is_not_covered() {
    for (tag, declared) in [("zh-Hant", "zh-Hans"), ("zh-Hans-CN", "zh-Hant-CN"), ("sr-Latn", "sr-Cyrl"), ("sr-Latn-RS", "sr-Cyrl-RS"), ("yue", "zh-HK"), ("zh", "zh-yue"), ("nb", "nn-NO")] {
        let s = heard_and_spoken(tag, &[declared], declared).unwrap();
        assert_eq!((s.recognition, s.synthesis), (Coverage::Unsupported, Coverage::Unsupported), "{tag} by {declared}");
    }
}
#[test]
fn a_script_only_one_side_names_is_not_claimed() {
    for (tag, declared) in [("zh", "zh-Hans"), ("zh-TW", "zh-Hans-CN"), ("sr", "sr-Latn")] {
        let s = heard_and_spoken(tag, &[declared], declared).unwrap();
        assert_eq!((s.recognition, s.synthesis), (Coverage::Unknown, Coverage::Unknown), "{tag} by {declared}");
    }
}
#[test]
fn the_region_that_is_used_is_reported_in_the_models_spelling() {
    use Coverage::*;
    for (tag, declared, coverage, used) in [
        ("en", &["en-gb", "en-us"][..], Narrower, Some("en-gb")),
        ("EN-us", &["en-gb", "en_US"], Exact, Some("en_US")),
        ("en-US", &["en-GB", "en"], PrimaryOnly, Some("en")),
        ("en-AU", &["fr", "en-US"], OtherVariety, Some("en-US")),
        ("ca-valencia", &["ca-ES"], Narrower, Some("ca-ES")),
        ("de-1996", &["de-1901"], OtherVariety, Some("de-1901")),
        ("zh-Hant-TW", &["zh-Hans", "zh", "zh-Hant"], PrimaryOnly, Some("zh-Hant")),
        ("zh-cmn-Hans", &["zh"], PrimaryOnly, Some("zh")),
        ("zh-yue", &["yue"], Exact, Some("yue")),
        ("zh", &["zh-Hans-CN", "zh-Hans-SG"], Unknown, Some("zh-Hans-CN")),
        ("sr", &["sr-Cyrl", "sr-Latn"], Unknown, None),
        ("sr", &["sr-Latn", "sr"], Exact, Some("sr")),
        ("am", &[], Unknown, None),
        ("am", &["ti"], Unsupported, None),
    ] {
        let s = heard_and_spoken(tag, declared, "und").unwrap();
        assert_eq!((s.recognition, s.recognition_tag.as_deref()), (coverage, used), "{tag} by {declared:?}");
    }
    // A voice that fits does not help when the model does not take the language
    let s = {
        let tts = json!({"model":"t","data":[{"id":"v","language":"en-us","default":false}],
"capabilities":{"languages":["fr"],"voice_mode":"preset","language_control":"explicit","coherent_input":true}});
        inspect(&json!({"model":"s","data":["en"]}), &tts, ("s", "t"), "v", "en").unwrap()
    };
    assert_eq!((s.synthesis, s.synthesis_tag), (Unsupported, None));
    // The model has both regions; the chosen voice speaks one of them
    let stt = json!({"model":"s","data":[]});
    let tts = json!({"model":"t","data":[{"id":"v","language":"en-gb","default":false},{"id":"d","language":null,"default":true}],
"capabilities":{"languages":["en-us","en-gb"],"voice_mode":"preset","language_control":"explicit","coherent_input":false}});
    for (voice, tag, coverage, used) in [("v", "en", Narrower, "en-gb"), ("v", "en-US", OtherVariety, "en-gb"), ("d", "en-GB", Exact, "en-gb")] {
        let s = inspect(&stt, &tts, ("s", "t"), voice, tag).unwrap();
        assert_eq!((s.synthesis, s.synthesis_tag.as_deref()), (coverage, Some(used)), "{voice} {tag}");
    }
}
#[test]
fn one_declared_tag_that_is_none_does_not_hide_the_others() {
    let stt = json!({"model":"s","data":["not a tag", "fr", "en"]});
    let mut tts = json!({"model":"t","data":[{"id":"v","language":"en","default":false}],
"capabilities":{"languages":["x y", "en"],"voice_mode":"preset","language_control":"explicit","coherent_input":true}});
    let found = inspect(&stt, &tts, ("s", "t"), "v", "en").unwrap();
    assert_eq!((found.recognition, found.synthesis), (Coverage::Exact, Coverage::Exact));
    // A broken speech model is not blamed on the recognizer
    tts["capabilities"]["languages"] = json!(["x y"]);
    let error = inspect(&stt, &tts, ("s", "t"), "v", "en").unwrap_err();
    assert_eq!(at_fault(&error, &stt, "s"), (crate::voice::failure::Role::Tts, "model_contract_error"));
}
