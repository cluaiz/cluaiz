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
