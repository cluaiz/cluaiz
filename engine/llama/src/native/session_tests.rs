use super::*;
use crate::ffi::llama_cpp;
use cluaiz_models::{capabilities::PackageCapabilities, GgufProber, StructuralDNA};

struct TestSession {
    session: NativeSession,
    dna: StructuralDNA,
    model: PathBuf,
    projector: PathBuf,
    settings: ActiveUserSettings,
}

fn load_test_session(context: u32) -> Result<TestSession> {
    let model = PathBuf::from(std::env::var("CLUAIZ_MEDIA_MODEL")?);
    let projector = PathBuf::from(std::env::var("CLUAIZ_MEDIA_PROJECTOR")?);
    let mut settings = ActiveUserSettings::default();
    settings.optimization.n_threads = Some(2);
    settings.optimization.n_threads_batch = Some(2);
    settings.optimization.custom_context_window = Some(context);
    let mut hw = HardwareProber::with_live_memory();
    hw.gpus.clear(); // test matches the CPU-only native load below
    let geometry = GgufProber::probe_geometry(&model)?;
    let plan = cluaiz_plan::Planner::create_plan(
        model.to_str().context("Test path UTF-8")?,
        &geometry,
        &hw,
        &settings,
    );
    if !plan.is_feasible() {
        bail!("Test model is infeasible: {}", plan.explanation);
    }
    // SAFETY: default parameter factories do not require native handles.
    let (mut mp, mut cp) = unsafe {
        (
            llama_cpp::llama_model_default_params(),
            llama_cpp::llama_context_default_params(),
        )
    };
    mp.n_gpu_layers = 0;
    mp.set_mmap(true);
    mp.use_extra_bufts = false;
    cp.n_ctx = context;
    cp.n_batch = 128;
    cp.n_ubatch = 128;
    cp.n_threads = 2;
    cp.n_threads_batch = 2;
    cp.offload_kqv = 0;
    cp.op_offload = 0;
    let mut dna = StructuralDNA::default();
    let llama = NativeLlama::load(
        model.to_str().context("Test path UTF-8")?,
        mp,
        cp,
        &mut dna,
        0,
        0,
        0,
        None,
    )?;
    Ok(TestSession {
        session: NativeSession::new(llama)?,
        dna,
        model,
        projector,
        settings,
    })
}

#[test]
#[ignore = "requires externally supplied CLUAIZ_MEDIA_MODEL and CLUAIZ_MEDIA_PROJECTOR files"]
fn test_session_real_projector_query_reuse_reload_unload_and_drop() -> Result<()> {
    let TestSession {
        mut session,
        dna: _,
        model,
        projector,
        mut settings,
    } = load_test_session(512)?;
    assert!(session.projector_support().is_none());
    let needs = MediaRequirements {
        weights_bytes: std::fs::metadata(&projector)?.len(),
        workspace_bytes: settings.media.limits.max_decoded_bytes(),
        decoded_bytes: 2,
    };
    assert!(session
        .ensure_projector(
            &projector,
            MediaRequirements {
                workspace_bytes: 0,
                ..needs
            },
            &settings,
            false
        )
        .is_err());
    assert!(session.projector_support().is_none());
    let support = session.ensure_projector(&projector, needs, &settings, false)?;
    assert!(support.vision || support.audio_sample_rate.is_some());
    let declared = PackageCapabilities::inspect(&model)?.supported_inputs();
    if declared.contains(&cluaiz_core::contracts::Modality::Image) {
        assert!(support.vision);
    }
    if declared.contains(&cluaiz_core::contracts::Modality::Audio) {
        assert!(support.audio_sample_rate.is_some());
    }
    let address = session
        .projector
        .as_ref()
        .expect("loaded projector")
        .test_address();
    assert_eq!(
        session.ensure_projector(&projector, needs, &settings, false)?,
        support
    );
    assert_eq!(
        session.ensure_projector(
            &projector,
            MediaRequirements {
                decoded_bytes: 1,
                ..needs
            },
            &settings,
            false
        )?,
        support
    );
    assert_eq!(
        session
            .projector
            .as_ref()
            .expect("reused projector")
            .test_address(),
        address
    );
    assert_eq!(
        session.media_budget().expect("budget").placement(),
        cluaiz_plan::media_budget::ProjectorPlacement::Cpu
    );
    let original_limits = settings.media.limits;
    settings.media.limits = cluaiz_core::media_limits::MediaLimits::new(1, 1)?;
    assert!(session
        .ensure_projector(&projector, needs, &settings, false)
        .is_err());
    assert_eq!(
        session
            .projector
            .as_ref()
            .expect("still loaded")
            .test_address(),
        address
    );
    settings.media.limits = original_limits;
    settings.optimization.n_threads_batch = Some(1);
    assert_eq!(
        session.ensure_projector(&projector, needs, &settings, false)?,
        support
    );
    assert_eq!(session.key.as_ref().expect("reloaded identity").threads, 1);
    session.unload_projector();
    assert!(session.projector_support().is_none());
    assert!(session.media_budget().is_none());
    assert!(session.key.is_none());
    assert!(session
        .ensure_projector(
            &projector.with_extension("missing-test-asset"),
            needs,
            &settings,
            false
        )
        .is_err());
    assert!(session.projector_support().is_none());
    let support = session.ensure_projector(&projector, needs, &settings, false)?;
    eprintln!("Native projector: vision={}, audio_rate={:?}, CPU session load/reuse/reload/unload/drop",
        support.vision, support.audio_sample_rate.map(|rate| rate.get()));
    drop(session); // paired owner drops a live projector before its model
    Ok(())
}

fn collect(output: &Arc<std::sync::Mutex<String>>) -> Box<dyn FnMut(String) -> bool + Send> {
    let output = Arc::clone(output);
    Box::new(move |piece| {
        output.lock().expect("test output lock").push_str(&piece);
        true
    })
}

#[test]
#[ignore = "requires externally supplied CLUAIZ_MEDIA_MODEL and CLUAIZ_MEDIA_PROJECTOR files"]
fn test_session_encoded_images_change_answers_and_recover_text() -> Result<()> {
    use base64::Engine;
    use cluaiz_core::{chat::ChatMessage, media::InputPart};
    use image::{DynamicImage, ImageOutputFormat, Rgb, RgbImage};
    use std::io::Cursor;

    let TestSession {
        mut session,
        dna,
        model: _,
        projector,
        settings,
    } = load_test_session(4096)?;
    let support = session.ensure_projector(
        &projector,
        MediaRequirements {
            weights_bytes: std::fs::metadata(&projector)?.len(),
            workspace_bytes: cluaiz_core::GIB,
            decoded_bytes: settings.media.limits.max_decoded_bytes(),
        },
        &settings,
        false,
    )?;
    assert!(support.vision);
    let directory = tempfile::tempdir()?;
    let resolver = cluaiz_media::source::SourceResolver::new(
        directory.path().to_path_buf(),
        settings.media,
        cluaiz_media::formats::FormatRegistry::default(),
    )?;
    let runtime = tokio::runtime::Runtime::new()?;
    let mut history = Vec::new();
    let mut previous_prompt = 0_usize;
    // Test-only encoded fixtures; neither their color nor ground truth enters the prompt.
    for (pixels, format, mime, expected) in [
        ([255, 0, 0], ImageOutputFormat::Png, "image/png", "red"),
        ([0, 0, 255], ImageOutputFormat::Png, "image/png", "blue"),
        (
            [0, 0, 255],
            ImageOutputFormat::Jpeg(90),
            "image/jpeg",
            "blue",
        ),
    ] {
        let mut encoded = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(RgbImage::from_pixel(128, 128, Rgb(pixels)))
            .write_to(&mut encoded, format)?;
        let request = ChatEnvelope {
            messages: vec![ChatMessage {
                role: "user".into(),
                content: vec![
                    InputPart::Text {
                        text: "What is the main color of this image? Reply with one color word only."
                            .into(),
                    },
                    InputPart::Image {
                        source: format!(
                            "data:{mime};base64,{}",
                            base64::engine::general_purpose::STANDARD.encode(encoded.get_ref())
                        ),
                    },
                ],
            }],
            samplers: cluaiz_core::SamplerDefaults {
                temp: Some(0.0),
                seed: Some(31),
                ..Default::default()
            },
            think_mode: "off".into(),
            reasoning_effort: Default::default(),
            reasoning_budget_message: None,
            chat_template_kwargs: None,
            grammar: None,
            response_format: None,
            tools: None,
            tool_choice: None,
            parallel_tool_calls: false,
            stop: Vec::new(),
            logit_bias: Vec::new(),
        };
        let mut prepared = runtime.block_on(cluaiz_media::request::prepare_chat(
            request,
            &resolver,
            |_| bail!("Inline image fixtures must not read local files"),
        ))?;
        let current_turn = prepared.messages.clone();
        prepared.messages.splice(0..0, history.clone());
        let output = Arc::new(std::sync::Mutex::new(String::new()));
        session.stream_prepared(prepared, 32, &dna, &settings, collect(&output))?;
        let report = session
            .llama
            .slot(super::super::context::FIRST_SLOT)
            .last_context
            .clone()
            .context("Media context report missing")?;
        eprintln!(
            "REAL MEDIA CACHE: cached={} prompt={} dropped={}",
            report.cache_n, report.prompt_tokens, report.dropped_messages
        );
        if !history.is_empty() {
            // Earlier turns, their images included, come from the KV cache instead of being encoded again
            assert_eq!(report.dropped_messages, 0);
            assert!(
                report.cache_n * 10 >= previous_prompt * 9,
                "earlier media turn was not reused"
            );
        }
        let answer = output.lock().expect("image output").clone();
        eprintln!("Shared {mime} -> native image encoder -> model answer: {answer}");
        let words: Vec<_> = answer
            .split(|character: char| !character.is_ascii_alphabetic())
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        assert_eq!(words, [expected], "Image answer must follow actual pixels");
        history.extend(current_turn);
        history.push(ChatMessage {
            role: "assistant".into(),
            content: vec![cluaiz_core::media::PreparedPart::Text { text: answer }],
        });
        previous_prompt = report.prompt_tokens;
    }
    // A text-only follow-up in the same chat reuses every image instead of encoding them again
    let mut follow_up = ChatEnvelope {
        messages: history.clone(),
        samplers: cluaiz_core::SamplerDefaults {
            temp: Some(0.0),
            seed: Some(31),
            ..Default::default()
        },
        think_mode: "off".into(),
        reasoning_effort: Default::default(),
        reasoning_budget_message: None,
        chat_template_kwargs: None,
        grammar: None,
        response_format: None,
        tools: None,
        tool_choice: None,
        parallel_tool_calls: false,
        stop: Vec::new(),
        logit_bias: Vec::new(),
    };
    follow_up.messages.push(ChatMessage {
        role: "user".into(),
        content: vec![cluaiz_core::media::PreparedPart::Text {
            text: "What color was the first image? Reply with one color word only.".into(),
        }],
    });
    let output = Arc::new(std::sync::Mutex::new(String::new()));
    session.stream_prepared(follow_up, 32, &dna, &settings, collect(&output))?;
    let report = session
        .llama
        .slot(super::super::context::FIRST_SLOT)
        .last_context
        .clone()
        .context("Media context report missing")?;
    eprintln!(
        "REAL MEDIA FOLLOW-UP: cached={} prompt={}",
        report.cache_n, report.prompt_tokens
    );
    assert!(
        report.cache_n * 10 >= previous_prompt * 9,
        "follow-up re-encoded earlier images"
    );
    assert!(output
        .lock()
        .expect("follow-up output")
        .to_ascii_lowercase()
        .contains("red"));
    assert_eq!(std::fs::read_dir(directory.path())?.count(), 0);
    let recovery = Arc::new(std::sync::Mutex::new(String::new()));
    super::super::stream::stream_tokens(
        &mut session.llama,
        "What is 2 plus 3? Reply with the digit only.",
        32,
        &dna,
        &[],
        collect(&recovery),
    )?;
    assert!(recovery.lock().expect("text recovery").contains('5'));
    Ok(())
}

#[test]
#[ignore = "requires model/projector and CLUAIZ_MEDIA_AUDIO_URL / CLUAIZ_MEDIA_EXPECTED"]
fn test_session_media_online_audio_and_text_regression() -> Result<()> {
    let url = std::env::var("CLUAIZ_MEDIA_AUDIO_URL")?;
    let expected = std::env::var("CLUAIZ_MEDIA_EXPECTED")?.to_lowercase();
    if expected.trim().is_empty() {
        bail!("Expected transcript fragment is required");
    }
    let TestSession {
        mut session,
        dna,
        model: _,
        projector,
        settings,
    } = load_test_session(4096)?;
    let plain = ChatEnvelope {
        messages: vec![cluaiz_core::chat::ChatMessage::new(
            "user",
            "What is 2 plus 3? Reply with the digit only.",
        )],
        samplers: cluaiz_core::SamplerDefaults {
            temp: Some(0.0),
            seed: Some(31),
            ..Default::default()
        },
        think_mode: "off".into(),
        reasoning_effort: Default::default(),
        reasoning_budget_message: None,
        chat_template_kwargs: None,
        grammar: None,
        response_format: None,
        tools: None,
        tool_choice: None,
        parallel_tool_calls: false,
        stop: Vec::new(),
        logit_bias: Vec::new(),
    };
    let plain_prompt = serde_json::to_string(&plain)?;
    let text_output = Arc::new(std::sync::Mutex::new(String::new()));
    super::super::stream::stream_tokens(
        &mut session.llama,
        &plain_prompt,
        32,
        &dna,
        &[],
        collect(&text_output),
    )?;
    assert!(text_output.lock().expect("text output").contains('5'));
    let needs = MediaRequirements {
        weights_bytes: std::fs::metadata(&projector)?.len(),
        workspace_bytes: cluaiz_core::GIB,
        decoded_bytes: settings.media.limits.max_decoded_bytes(),
    };
    let support = session.ensure_projector(&projector, needs, &settings, false)?;
    assert!(support.audio_sample_rate.is_some());
    let runtime = tokio::runtime::Runtime::new()?;
    let resolver = cluaiz_media::source::SourceResolver::new(
        std::env::temp_dir().join("cluaiz-media-demo"),
        settings.media,
        cluaiz_media::formats::FormatRegistry::default(),
    )?;
    let request = ChatEnvelope { messages: vec![cluaiz_core::chat::ChatMessage {
        role: "user".into(), content: vec![cluaiz_core::media::InputPart::Text {
            text: "Transcribe the spoken words in this audio. Reply only with the transcript.".into() },
            cluaiz_core::media::InputPart::Audio { source: url }] }], samplers: plain.samplers,
        think_mode: plain.think_mode, reasoning_effort: plain.reasoning_effort,
        reasoning_budget_message: None, chat_template_kwargs: None, grammar: None, response_format: None, tools: None, tool_choice: None, parallel_tool_calls: false, stop: Vec::new(), logit_bias: Vec::new() };
    let prepared = runtime.block_on(cluaiz_media::request::prepare_chat(
        request,
        &resolver,
        |_| bail!("This demo requires an HTTP audio URL, not a local file"),
    ))?;
    let output = Arc::new(std::sync::Mutex::new(String::new()));
    session.stream_prepared(prepared.clone(), 96, &dna, &settings, collect(&output))?;
    let answer = output.lock().expect("audio output").clone();
    eprintln!("Shared HTTP audio -> native encoder -> model answer: {answer}");
    assert!(
        answer.to_lowercase().contains(&expected),
        "Audio response did not match expected fragment: {answer}"
    );
    assert!(session
        .stream_prepared(
            prepared.clone(),
            session.llama.n_ctx as usize + 1,
            &dna,
            &settings,
            Box::new(|_| true)
        )
        .is_err());
    assert!(session
        .stream_prepared(prepared, 96, &dna, &settings, Box::new(|_| false))
        .is_err());
    let recovery = Arc::new(std::sync::Mutex::new(String::new()));
    super::super::stream::stream_tokens(
        &mut session.llama,
        &plain_prompt,
        32,
        &dna,
        &[],
        collect(&recovery),
    )?;
    assert!(recovery.lock().expect("recovery output").contains('5'));
    Ok(())
}
