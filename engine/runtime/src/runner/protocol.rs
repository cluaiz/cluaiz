//! What the server and a model process say to each other. Both are the same program (the version is checked
//! in `Hello`), so the messages may change freely between releases.

use crate::host::ModelDescription;
use crate::{load_events::LoadEvent, load_history::Record};
use cluaiz_core::media::{DecodedAudio, DecodedImage, PreparedPart, RGB8_CHANNELS};
use cluaiz_core::processing::ProcessingEvent;
use cluaiz_core::{ActiveUserSettings, ChatEnvelope, ChatMessage};
use cluaiz_plan::ExecutionPlan;
use llama_engine::native::media::ProjectorSupport;
use llama_engine::{ContextReport, GenerationTimings, ThinkingReport};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Pieces of text a model process may send ahead of what the client took, per request. As many wait in the
/// channel of a request that runs inside the server.
pub(crate) const WINDOW: usize = 128;

#[derive(Serialize, Deserialize)]
pub(crate) enum ToRunner {
    /// The user's settings, sent before a load or a request when they changed
    Settings(Box<ActiveUserSettings>),
    Load(Box<Load>),
    Unload { call: u64 },
    ThinkingTags { call: u64, template: Option<String> },
    CountTokens { call: u64, texts: Vec<String> },
    SaveKv { call: u64, chat: String },
    Generate(Box<Generate>),
    /// The client took `pieces` more
    Credit { id: u64, pieces: usize },
    /// Stop the request; `gone`: nobody reads its text any more
    Cancel { id: u64, gone: bool },
    SkipReasoning { id: u64 },
    /// Answer to `FreeOthers`
    Freed { freed: bool },
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Load {
    pub call: u64,
    pub model_id: String,
    pub model_path: String,
    pub settings: ActiveUserSettings,
    /// Measured memory use (`vram_use`), which only the server reads and writes on disk
    pub margins: HashMap<String, f64>,
    /// The server holds speech or embedding models: their memory is not this model's
    pub others_loaded: bool,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Generate {
    pub id: u64,
    pub max_tokens: usize,
    pub expected_key: Option<String>,
    pub chat: Option<String>,
    pub persist: bool,
    pub input: Input,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Input {
    Text(String),
    /// The pixels and samples follow the message as the frame's data, in the order of the parts
    Media { request: ChatEnvelope<Vec<Part>>, settings: Box<ActiveUserSettings>, progress: bool },
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Part {
    Text(String),
    Image { width: u32, height: u32 },
    Audio { sample_rate: u32, channels: u16, samples: usize },
}

#[derive(Serialize, Deserialize)]
pub(crate) enum FromRunner {
    Hello { version: String },
    /// The model loaded now (none: nothing), sent before the reply to a load or unload
    State(Option<Box<ModelState>>),
    Reply { call: u64, result: Result<serde_json::Value, Failure> },
    Text { id: u64, pieces: Vec<String> },
    End { id: u64, timings: Option<GenerationTimings>, thinking: Option<ThinkingReport>, context: Option<ContextReport> },
    Progress { id: u64, event: ProcessingEvent },
    Projector(Option<ProjectorState>),
    Margins(HashMap<String, f64>),
    LoadEvent { event: LoadEvent },
    History { record: Record },
    /// Free the server's idle speech and embedding models for the chat model
    FreeOthers,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Failure {
    pub message: String,
    /// No placement fits the memory (`PlacementRefused`)
    pub refused: bool,
}

/// What the server answers about the loaded model without asking the model process
#[derive(Serialize, Deserialize)]
pub(crate) struct ModelState {
    pub model_id: Option<String>,
    pub model_path: Option<String>,
    pub fingerprint: Option<String>,
    pub plan: Option<ExecutionPlan>,
    pub settings: Option<ActiveUserSettings>,
    pub context_tokens: Option<u32>,
    pub description: Option<ModelDescription>,
    #[allow(clippy::type_complexity)]
    pub template_tags: Option<(Option<String>, (Option<String>, Option<String>))>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProjectorState {
    pub path: std::path::PathBuf,
    pub support: Option<ProjectorSupport>,
}

/// Decoded media on its way to the pipe; clones share the buffers of the request
pub(crate) enum Data {
    Image(DecodedImage),
    Audio(DecodedAudio),
}

impl Data {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Image(image) => image.pixels().len(),
            Self::Audio(audio) => std::mem::size_of_val(audio.samples()),
        }
    }
}

type Prepared = ChatEnvelope<Vec<PreparedPart>>;

/// `request` with every part mapped
fn map_parts<A, B>(request: ChatEnvelope<Vec<A>>, mut map: impl FnMut(A) -> anyhow::Result<B>) -> anyhow::Result<ChatEnvelope<Vec<B>>> {
    let ChatEnvelope {
        messages, samplers, think_mode, reasoning_effort, reasoning_budget_message, chat_template_kwargs, grammar, response_format, tools,
        tool_choice, parallel_tool_calls, stop, logit_bias,
    } = request;
    let messages = messages
        .into_iter()
        .map(|m| Ok(ChatMessage { role: m.role, content: m.content.into_iter().map(&mut map).collect::<anyhow::Result<_>>()? }))
        .collect::<anyhow::Result<_>>()?;
    Ok(ChatEnvelope {
        messages, samplers, think_mode, reasoning_effort, reasoning_budget_message, chat_template_kwargs, grammar, response_format, tools,
        tool_choice, parallel_tool_calls, stop, logit_bias,
    })
}

/// Splits a prepared request into its message and its buffers
pub(crate) fn detach_media(request: Prepared) -> anyhow::Result<(ChatEnvelope<Vec<Part>>, Vec<Data>)> {
    let mut data = Vec::new();
    let request = map_parts(request, |part| {
        Ok(match part {
            PreparedPart::Text { text } => Part::Text(text),
            PreparedPart::Image { image } => {
                let part = Part::Image { width: image.width(), height: image.height() };
                data.push(Data::Image(image));
                part
            }
            PreparedPart::Audio { audio } => {
                let part = Part::Audio { sample_rate: audio.sample_rate(), channels: audio.channels(), samples: audio.samples().len() };
                data.push(Data::Audio(audio));
                part
            }
        })
    })?;
    Ok((request, data))
}

/// The request as it was before `detach_media`
pub(crate) fn attach_media(request: ChatEnvelope<Vec<Part>>, mut data: &[u8]) -> anyhow::Result<Prepared> {
    let mut take = |bytes: Option<usize>| -> anyhow::Result<&[u8]> {
        let (part, rest) = bytes.and_then(|bytes| data.split_at_checked(bytes)).ok_or_else(|| anyhow::anyhow!("media shorter than its description"))?;
        data = rest;
        Ok(part)
    };
    map_parts(request, |part| {
        Ok(match part {
            Part::Text(text) => PreparedPart::Text { text },
            Part::Image { width, height } => {
                let bytes = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(RGB8_CHANNELS));
                PreparedPart::Image { image: DecodedImage::new(width, height, take(bytes)?.into())? }
            }
            Part::Audio { sample_rate, channels, samples } => {
                let bytes = take(samples.checked_mul(4))?;
                let samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                PreparedPart::Audio { audio: DecodedAudio::new(sample_rate, channels, samples.into())? }
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn request(content: Vec<PreparedPart>) -> Prepared {
        ChatEnvelope {
            messages: vec![ChatMessage { role: "user".into(), content }],
            samplers: cluaiz_core::SamplerDefaults { temp: Some(0.1), ..Default::default() },
            think_mode: "off".into(),
            reasoning_effort: Default::default(),
            reasoning_budget_message: None,
            chat_template_kwargs: None,
            grammar: None,
            response_format: None,
            tools: None,
            tool_choice: None,
            parallel_tool_calls: false,
            stop: vec!["END".into()],
            logit_bias: vec![(5, -1.5)],
        }
    }

    #[test]
    fn media_and_options_arrive_as_they_were_sent() {
        let image = DecodedImage::new(2, 1, std::sync::Arc::from([1, 2, 3, 4, 5, 6])).unwrap();
        let audio = DecodedAudio::new(16_000, 1, std::sync::Arc::from([0.25, -0.1])).unwrap();
        let sent = request(vec![PreparedPart::Image { image }, PreparedPart::Text { text: "look".into() }, PreparedPart::Audio { audio }]);
        let (message, data) = detach_media(sent).unwrap();
        let mut bytes = Vec::new();
        for data in &data {
            match data {
                Data::Image(image) => bytes.extend_from_slice(image.pixels()),
                Data::Audio(audio) => super::super::frame::write_samples(&mut bytes, audio.samples()).unwrap(),
            }
        }
        assert_eq!(bytes.len(), data.iter().map(Data::len).sum::<usize>());
        let json = serde_json::to_vec(&message).unwrap();
        let got = attach_media(serde_json::from_slice(&json).unwrap(), &bytes).unwrap();
        assert_eq!((got.samplers.temp, got.stop, got.logit_bias), (Some(0.1), vec!["END".to_string()], vec![(5, -1.5)]));
        match &got.messages[0].content[..] {
            [PreparedPart::Image { image }, PreparedPart::Text { text }, PreparedPart::Audio { audio }] => {
                assert_eq!((image.width(), image.pixels(), text.as_str()), (2, &[1, 2, 3, 4, 5, 6][..], "look"));
                assert_eq!((audio.sample_rate(), audio.samples()), (16_000, &[0.25, -0.1][..]));
            }
            other => panic!("{other:?}"),
        }
        assert!(attach_media(serde_json::from_slice(&json).unwrap(), &bytes[1..]).is_err());
    }

    #[test]
    fn reports_keep_their_words() {
        let context = ContextReport { stop: "limit", cause: "append", n_tokens: 7, ..Default::default() };
        let sent = serde_json::to_string(&FromRunner::End { id: 1, timings: None, thinking: None, context: Some(context) }).unwrap();
        let FromRunner::End { context: Some(got), .. } = serde_json::from_str(&sent).unwrap() else { panic!("{sent}") };
        assert_eq!((got.stop, got.cause, got.n_tokens, got.finish_reason()), ("limit", "append", 7, "length"));
    }
}
