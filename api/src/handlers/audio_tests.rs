//! Shared audio selection/options tests; excluded from production builds.
use super::*;
fn request() -> AudioExecuteRequest {
    AudioExecuteRequest {
        model: None,
        task: None,
        instruction: None,
        input_source: InputSource {
            source_type: "text".into(),
            data: "sample".into(),
        },
        parameters: None,
        keep_alive: None,
    }
}
#[test]
fn test_unsupported_audio_options_are_errors() {
    let mut request = request();
    assert!(validate_options(&request, AudioTask::TextToSpeech).is_ok());
    request.parameters = Some(AudioParameters {
        voice_id: Some("hf_alpha".into()),
        speed: Some(1.5),
        ..Default::default()
    });
    let options = validate_options(&request, AudioTask::TextToSpeech).unwrap();
    assert_eq!(
        (options.voice.as_deref(), options.speed),
        (Some("hf_alpha"), Some(1.5))
    );
    assert!(validate_options(&request, AudioTask::SpeechToText).is_err());
    request.parameters = Some(AudioParameters {
        voice_id: Some("default".into()),
        ..Default::default()
    });
    assert!(validate_options(&request, AudioTask::TextToSpeech)
        .unwrap()
        .voice
        .is_none());
    request.parameters = Some(AudioParameters {
        speed: Some(9.0),
        ..Default::default()
    });
    assert!(validate_options(&request, AudioTask::TextToSpeech).is_err());
    // The text's language for TTS; the speaker's languages only for STT
    request.parameters = Some(AudioParameters {
        language: Some("cs".into()),
        ..Default::default()
    });
    assert_eq!(
        validate_options(&request, AudioTask::TextToSpeech)
            .unwrap()
            .language
            .as_deref(),
        Some("cs")
    );
    request.parameters = Some(AudioParameters {
        language: Some("not a code!".into()),
        ..Default::default()
    });
    assert!(validate_options(&request, AudioTask::TextToSpeech).is_err());
    request.parameters = Some(AudioParameters {
        languages: vec!["hi".into()],
        ..Default::default()
    });
    assert!(validate_options(&request, AudioTask::TextToSpeech).is_err());
    assert!(validate_options(&request, AudioTask::SpeechToText).is_ok());
    request.parameters = Some(AudioParameters {
        timestamps: Some(true),
        ..Default::default()
    });
    assert!(validate_options(&request, AudioTask::SpeechToText).is_err());
    request.parameters = None;
    request.keep_alive = Some(-2);
    assert!(validate_options(&request, AudioTask::SpeechToText).is_err());
}
#[test]
fn speaker_tags_keep_their_spelling_and_the_request_limit() -> anyhow::Result<()> {
    let mut input = request();
    for (tags, valid) in [
        (vec!["es-419", "sr_Latn_RS", "zh-Hant"], true),
        (vec!["fr", "fr--CA"], false),
        (vec!["sw"; MAX_SPEAKER_LANGUAGES], true),
        (vec!["sw"; MAX_SPEAKER_LANGUAGES + 1], false),
    ] {
        input.parameters = Some(AudioParameters {
            languages: tags.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        });
        let result = validate_options(&input, AudioTask::SpeechToText);
        assert_eq!(result.is_ok(), valid);
        if let Err(error) = &result {
            let reason = if tags.len() > MAX_SPEAKER_LANGUAGES { "at most" } else { "languages[1]" };
            assert!(error.to_string().contains(reason));
        }
        if valid {
            assert_eq!(result?.languages, tags);
        }
        assert!(validate_options(&input, AudioTask::TextToSpeech).is_err());
    }
    for tag in ["auto", "AUTO", "es-419", "yue-Hant-HK"] {
        input.parameters = Some(AudioParameters {
            language: Some(tag.to_owned()),
            ..Default::default()
        });
        let options = validate_options(&input, AudioTask::TextToSpeech)?;
        assert_eq!(options.language.as_deref(), Some(tag));
    }
    Ok(())
}

#[test]
fn test_explicit_missing_model_is_not_replaced() {
    let entry:ModelRegistryEntry=serde_json::from_value(json!({
        "id":"model-long","category":"tts","format_type":"ONNX","huggingface_repo":"",
        "local_dir":"","files":[],"extra_files":null,"supported_tasks":["text-to-speech"],"requires_gpu":false,
        "metadata":{"architecture":"test","parameters":"","context_window":"",
        "quantization":null,"bit_depth":null,"chat_template":null}
    })).expect("Test registry fixture");
    let mut registry = ModelRegistry::default();
    registry.installed_models.insert(entry.id.clone(), entry);
    assert_eq!(
        select_model(&registry, None, None, AudioTask::TextToSpeech)
            .expect("Declared TTS model")
            .id,
        "model-long"
    );
    assert!(select_model(
        &registry,
        Some("model"),
        Some("other"),
        AudioTask::TextToSpeech
    )
    .is_err());
}

#[test]
fn response_format_takes_only_a_whole_wav() {
    assert_eq!(wants_raw_wav(&json!({ "input": "x" })), Ok(false));
    assert_eq!(wants_raw_wav(&json!({ "input": "x", "response_format": null })), Ok(false));
    assert_eq!(wants_raw_wav(&json!({ "input": "x", "response_format": "wav", "stream": false })), Ok(true));
    assert!(wants_raw_wav(&json!({ "input": "x", "response_format": "mp3" })).unwrap_err().contains("\"wav\""));
    assert!(wants_raw_wav(&json!({ "input": "x", "response_format": "wav", "stream": true })).is_err());
}

#[tokio::test]
async fn a_raw_wav_is_the_body_and_an_error_stays_json() {
    let answer = |audio: &str| Json(json!({ "output": { "audio_data": audio } })).into_response();
    let wav = raw_wav(answer("data:audio/wav;base64,UklGRg==")).await;
    assert_eq!((wav.status(), wav.headers()["content-type"].to_str().unwrap()), (StatusCode::OK, "audio/wav"));
    assert_eq!(&axum::body::to_bytes(wav.into_body(), 99).await.unwrap()[..], b"RIFF");
    assert_eq!(raw_wav(answer("data:audio/mpeg;base64,UklGRg==")).await.status(), StatusCode::BAD_GATEWAY);
    let refused = raw_wav(http_error(StatusCode::NOT_FOUND, "model_not_found", "no model")).await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
}
