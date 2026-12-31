<!-- name: engine/onnx/src/audio
description: ONNX speech to text and text to speech: model families, required files and voices. -->

# ONNX speech (`engine/onnx/src/audio/`)

Speech with ONNX models: speech to text (Whisper, Moonshine) and text to speech (Kokoro, Piper and
experimental families). Reading and decoding the audio file is done by `engine/media`; this folder prepares the
model's input and runs the model.

![Text goes through reading preparation and a TTS family adapter (Kokoro, Piper, Supertonic, Chatterbox, CosyVoice, Matcha, OmniVoice) to a WAV; audio is decoded and prepared for Whisper](../../../../docs/assets/engine/speech-pipeline.png)

## At a glance

- **Platform Support:** Linux x86_64, macOS ARM64, Windows x86_64, Android AArch64.
- **Reusability Level:** Backend-owned model processing; common audio preparation is imported directly from cluaiz-media.

Audio8 required asset paths come from `cluaiz-core::model_assets`, shared with discovery/installation. The backend keeps numerical layout/dimension checks, actual graph sessions, voice conditioning and sampling. Prompt/sampler data remains in its backend protocol JSON; generator/decoder/tokenizer filenames have one shared owner.
---

## How it works

```mermaid
graph TD
    S["STT local file / inline audio"] --> R["cluaiz_media::source::read_local_or_inline"]
    R --> P["cluaiz_media::audio::decode_audio"]
    P --> Q["Explicit mono / peak / rate preparation"]
    Q --> STT["Whisper spectrogram and encoder / decoder graphs"]
    A["Text Prompt Input"] --> B["tts_router::route_tts_inference"]
    U["Prepared PCM / typed text from API"] --> V["media::execute_prepared_audio"]
    V -->|"Prepared PCM"| STT
    V -->|"Typed text"| T["tts_router::route_tts_text"]
    T --> R1["reading::prepare: spoken symbols, bracket content, phrase breaks"]
    B --> R1
    R1 --> C["family_adapter::FamilyAdapter::detect_family"]
    C --> D{"TtsFamily Variant"}
    
    D -->|"Kokoro"| E["families::kokoro::execute"]
    D -->|"VitsPiper"| F["families::vits_piper::execute"]
    D -->|"Supertonic"| G["families::supertonic::execute"]
    D -->|"Chatterbox"| H["families::chatterbox::execute"]
    D -->|"CosyVoice"| I["families::cosyvoice::execute"]
    D -->|"Audio8"| J["families::audio8::execute"]
    D -->|"Matcha"| K["families::matcha::execute"]
    D -->|"OmniVoice"| L["families::omnivoice::execute"]
    
    E --> PJ["reading::append_audio: guarded boundary pauses"]
    F --> PJ
    PJ --> M["sanitize_audio_pcm"]
    G --> M
    H --> M
    I --> M
    J --> M
    K --> M
    L --> M
    
    M --> N["vocoder::NativeVocoder (WAV Header Base64 Output)"]
```

---

## Interface
### Hindi pronunciation input boundaries

`tts/rules_g2p.rs` uses per-language `data/g2p_rules/*.json` rules. Abugida files may declare `ignored_characters` (formatting controls or elision signs) and `word_separators` (internal word boundaries). Hindi declares ZWJ/ZWNJ and avagraha as ignored, and selected hyphens, slash and apostrophes as separators. Each piece runs through the existing vowel/schwa rules independently; formatting controls do not split consonant conjuncts. Other languages retain their own policy; Hindi does not override a preferred same-script language merely because it accepts a separator.

Hindi examples include decomposed nasal vowels (`में`, `एँ`), anusvara before non-stop consonants, Om, vocalic vowels/signs and avagraha. Vocalic R/L mappings follow this Hindi rule file's existing pronunciation convention; they do not certify Vedic/Sanskrit recitation. Nasalization and vowel length remain separate phoneme symbols and must survive the selected model's symbol conversion.

`PhonemeMap::require_phonemes` rejects sequences containing only that package's pad/BOS/EOS IDs before either Kokoro or Piper inference. A nonempty token vector alone does not prove any speech content was encoded. This prevents unsupported-only input from producing a meaningless waveform. It does not detect every omitted symbol or certify pronunciation quality.

Run `cargo test -p onnx-engine --offline --lib -- audio::tts` in an isolated home. The ignored `actual_pronunciations_fit_installed_model_symbols` test additionally requires `CLUAIZ_TTS_TEST_MODEL` pointing to a staged genuine package and checks actual symbol coverage. Real waveform/listening acceptance is separate from IPA, token-count and HTTP-success tests.

### Dutch context and Vietnamese syllable data

Alphabet JSON rules may use `before_sequence`/`after_sequence` for consecutive neighboring classes without consuming them. Dutch uses this for the open-syllable vowel approximation and a limited unstressed ending; doubled written consonants emit one consonant. This does not replace stress/morphology or dictionary lookup. Sources: [official open-syllable spelling](https://woordenlijst.org/zoeken/leidraad/2/1.html), [consonant doubling](https://woordenlijst.org/zoeken/leidraad/2/2.html).

Vietnamese OOV syllables use canonical decomposition to extract tone marks, reconstruct the remaining vowel-quality letters, then append the configured tone after the segmental sequence. `suffix_marks`, `default_suffix`, `checked_endings` and `checked_suffixes` are data-owned; existing languages keep empty defaults. The Northern/Hanoi-oriented data follows [Kirby2011](https://doi.org/10.1017/S0025100311000181), with documented segmental approximations. Model-specific missing-symbol fallbacks keep longer tone sequences ahead of their shorter prefixes and retain glottal stops. A model's tone arrows approximate pitch contours and do not certify Vietnamese phonation, intelligibility or all dialects. Existing dictionary lookup remains first; native WAV/transcription acceptance is separate. When no Vietnamese voice exists, the language data prefers an available Chinese voice; this remains a fallback, not a native Vietnamese voice or listening certification.

### Whisper decoding

`stt/decoder.rs` decodes greedily as the reference does. Word error rates of 40 FLEURS test clips (CC-BY 4.0), CPU,
2026-12-23, from a Python copy of both decoders:

| Decision | Why | Alternative not taken |
|---|---|---|
| No repetition penalty; a text that repeats itself is cut and ended | The penalty of 1.25 fell on the byte tokens that Hindi needs again and again and pushed the text out of its script. With the points below, whisper-small INT8 in Hindi went from 76.8% to 58.9%, whisper-base INT8 in English from 23.2% to 11.9% | A smaller penalty |
| The limit is the length of the decoder, not tokens per second | One Hindi letter can take three tokens | A budget for each script |
| The suppressed tokens of `generation_config.json` are used | The reference does it | A list of our own |
| A pass over a recording that grows begins with the tokens of the pass before (`Growing`) | One run of the decoder checks all of them. Only new words cost a run each | Decode from the beginning each time |
| A word the model gives less than half of the probability is shown only when a second pass says it too (`Growing::sure`) | Changed words in the live text fell from 141 to 68 on 20 English clips, and the text came 0.15 s later | Show all: words flicker |
| The model shows whether it writes time marks (`wants_marks`): its scores after the task token are read in the first step, which is made anyway | A model trained only on text with marks loses its way without them: whisper-base-hindi (collabora) had 99.3% word errors without marks and 18.8% with them. It gives the marks 1.000 of the probability, a model trained without them 0.000. Only a model that wants marks takes one step more. The marks are not in the text | A setting for each model, or marks for all: more steps for each sentence |
| Only the cached decoder has a memory arena on the CPU (`load_audio_package`) | The arena keeps the most memory a run ever took. Without it in the encoder and the first decoder, 2 threads, six passes: whisper-base INT8 took 505 MB, not 705, and 1231 ms, not 1165; whisper-base-hindi 514 MB, not 750, and 1694 ms, not 1646 | No arena at all: 285 MB, and 2508 ms |
| The encoder always gets the whole 30 s window | Cut to the length of the sound plus 2 s it is two to three times faster and as good in English (7.4% and 6.6%), but whisper-small gets worse in Hindi (58.0% to 67.0%) and in Hindi mixed with English (84.6% to 118.2%) | The shorter window |

The model decides more than the decoder. Hindi through the Engine (INT8, 2 cores, 40 FLEURS clips and 20 sentences said
by `hf_alpha`, word error rate and time for each clip):

| Model | Files | FLEURS before | FLEURS now | Said by the voice, now | Time |
|---|---|---|---|---|---|
| whisper-small | 390 MB | 76.6% | 59.8% | 52.7% | 6.1 s |
| whisper-hindi-small (vasista22) | 706 MB | 88.1% | 15.8% | 55.6% | 5.3 s |
| whisper-base-hindi (collabora) | 125 MB | not usable | 20.1% | 18.3% | 2.7 s |

The two Hindi models cannot write English (99% word errors), and in sentences that mix both languages every model here
stays above 80%, because each writes the English words in Hindi letters and the reference has them in Latin ones.
whisper-base writes Hindi in Latin letters or wrongly in every setting (about
103%), also with the reference implementation.

Models for calls in Hindi and in Hindi mixed with English: 60 recordings of human speech in each set (FLEURS, OpenSLR 104, Common Voice with an
Indian accent), INT8 or Q4, 4 threads of an AMD EPYC server CPU, a Python copy of this decoder ([run 170](../../../../test/cloud/runs/2026-12-25-run170-voice-jobs-speech/SUMMARY.md)).
*By sound* counts a word as right when its consonants fit, whatever script it is written in; counted by letters, every
transcript of Hindi in Latin letters is 100% wrong:

| Model | Files | Licence | Hindi, by sound | Hindi with English words, by sound | Indian English, word errors | A turn of Hindi, median | Memory | Writes Hindi in |
|---|---|---|---|---|---|---|---|---|
| whisper-base | 125 MB | Apache-2.0 | 57% | 82% | 23% | 0.8 s | 0.8 GB | Latin letters that spell no word, at times Urdu |
| whisper-small | 377 MB | Apache-2.0 | 30% | 60% | 12% | 2.7 s | 1.4 GB | Devanagari |
| whisper-large-v3-turbo Q4 | 1038 MB | MIT | 13% | 34% | 7% | 7.8 s | 2.6 GB | Devanagari, English words often in Latin |
| Whisper-Hindi2Hinglish-Swift | 125 MB | Apache-2.0 | 17% | 32% | 28% | 1.0 s | 0.9 GB | Latin (Hinglish) |
| Whisper-Hindi2Hinglish-Apex | 1063 MB | Apache-2.0 | 14% | 35% | 28% | 6.9 s, beside other work | 1.9 GB | Latin (Hinglish) |
| whisper-base-hindi (collabora) | 125 MB | CC-BY-4.0 | 10% | 92% | not measured | 2.0 s | 0.9 GB | Devanagari |
| whisper-hindi-small (vasista22) | 677 MB | Apache-2.0 | 8% | 64% | 100% | 2.8 s | 1.4 GB | Devanagari |

The language a model is told matters as much as the model. Told `en`, as in a call with an English voice, whisper-base has 95% of
the Hindi words wrong by sound and whisper-small 94%: they write English sentences nobody said. Told `languages: [en, hi]` they find Hindi in
59 of 60 recordings and have 57% and 31%, and English stays as it was. Through the Engine itself Swift has 16% in Hindi whatever it is told,
and takes 0.6 s for a recording of about ten seconds (whisper-base 0.55 s, whisper-small 2.2 s, both with two languages to choose from).

### Reading punctuation, parentheses and operators

`tts/reading.rs` is the shared text preparation owner. `data/reading_rules.json` stores spoken operator labels, Unicode aliases and phrase-break policy. Brackets become parenthetical boundaries; their contents are retained. The typed text path never extracts voice commands from user text. The legacy adapter unwraps nested text envelopes and accepts a voice only in the envelope prefix; typed API voice transport remains separate work.

Operator labels cover English and the existing22 rule-language codes. They come from [Unicode CLDR](https://github.com/unicode-org/cldr-json) commit `91c267402229a59e3ef2774544f001bf959e8809`; Hindi/English use documented shorter editorial forms. The Unicode-3.0 license is in `tts/data/CLDR-LICENSE.txt` and the CLI's bundled third-party notices. Rust contains no language-word replacement list. Same-script model preferences use the existing G2P rule data, so Marathi/Nepali are not automatically relabeled Hindi.

Pauses are configured by mark: comma 120 ms, parenthesis 100 ms, sentence 280 ms, paragraph 360 ms, end of a line 240 ms. Quiet samples are those below 0.5% of the peak of their phrase; louder ones are never cut, and 20 ms stay next to the voice.

**Kokoro says a whole sentence in one run** (`tts/phrasing.rs`): the marks inside a sentence (`joined_pause_ms`) are left to the voice, which then speaks the sentence with one melody. Its own pauses, measured on 2026-12-23 with five voices, are 120 to 240 ms at a comma and 240 to 380 ms at the end of a sentence. The quiet it puts around every run (260 to 530 ms before, 450 to 730 ms after) is cut (`reading::voiced`), and the pause of the last mark is added (`reading::end_audio`), so that the next sentence of a call may follow at once.

| Three sentences of a call, `af_heart` / `hf_alpha` | Before | Now |
|---|---|---|
| Pause between two sentences | 760 to 800 ms / 930 to 970 ms | 340 to 370 ms / 340 to 350 ms |
| Request to the first word that sounds | 770, 1110, 972 ms / 758, 1393, 1081 ms | 354, 641, 485 ms / 374, 828, 690 ms |

When someone listens while the speech is made, the first run gets only as many letters as this machine makes in 400 ms, and each later one as many as the sound that waits allows; the speed is measured on every run. A slow machine therefore begins with the first part of the sentence, up to a comma, and a fast one says the sentence whole. Alternative not taken: a run for each comma, as Piper still does. It is the fastest start on every machine, but each part falls in tone as if the sentence ended.

**Word times** (`tts/word_times.rs`): Kokoro predicts how many frames each of its tokens sounds. That value is not an output of the exported graph, so it is declared as one when the graph is loaded (`kokoro::with_durations`: a few bytes behind the file in memory, the file on disk stays as it is). The sound is the same bit by bit, and the frames multiplied by 600 are exactly the samples (75,000, 48,600 and 45,000 in three phrases). A graph without this value, or with its weights in a second file, speaks without times. A number that is read as several words is one word of the text. When a text is not read word by word (`5 - 3`), its times are spread evenly. Alternative not taken: finding the words in the sound with the recognition model, which costs a run of another model for each sentence.

Decimal/grouping/time separators between digits, configured abbreviations, internal word hyphens/apostrophes and URI/email structure are preserved. Full number-to-word grammar, general math/Markdown/URL reading, arbitrary abbreviation expansion, emotional emphasis and all-language voice quality are not implemented or certified by this policy. Unsupported language/operator combinations fail explicitly; punctuation-only input is not sent to the model as speech. Regression inputs live in test-only `data/reading_tests.json`.

- **Core Router Entry:** `tts_router::route_tts_inference(engine, session, prompt, tokenizer) -> Result<String>`
- **Typed entries:** `route_tts_text(engine, session, text)` preserves text at the transport boundary; `OnnxEngine::execute_stt_prepared` accepts shared PCM without source fetching. Legacy tagged prompts adapt to these entries.
- **Audio Sanitizer:** `tts_router::sanitize_audio_pcm(pcm: Vec<f32>) -> Result<Vec<f32>>`
- **Family Inspector:** `family_adapter::FamilyAdapter::detect_family(model_dir, sessions) -> TtsFamily`
- **Asset Gate:** `family_adapter::FamilyAdapter::validate_package_inventory(family, model_dir) -> Result<()>`
- **Export Type:** Public Rust modules through `onnx_engine`; native inference is delegated to ONNX Runtime through `ort`.

---

## Files
### A. Core Audio Subsystem (`src/audio/`)
- [`config.rs`](./config.rs):
  - **Logic:** Dynamic JSON config parser (`config.json`, `preprocessor_config.json`, `generation_config.json`).
  - **Why:** Resolves model parameters and special token IDs across Whisper and TTS pipelines.
- **Shared input preparation:** `cluaiz_media::source`, `cluaiz_media::audio`, `cluaiz_media::resample` own bounded local/data URI reads, codec decoding, channel conversion and rate conversion. `stt/loader.rs` and its re-exports are removed. Remote audio must first be resolved by the asynchronous shared source resolver; this synchronous legacy STT entry does not download URLs.
- [`spectrogram.rs`](./stt/spectrogram.rs):
  - **Logic:** Computes log-mel features using the validated processor configuration. Numerical parity with every upstream processor has not been measured.
- [`mel_bank.rs`](./stt/mel_bank.rs):
  - **Logic:** Builds dynamic Slaney mel filterbank matrices (80 and 128 channels).
- [`decoder.rs`](./stt/decoder.rs):
  - **Logic:** Autoregressive ONNX inference loop executing encoder-decoder transformer layers.
  - **Input policy:** Typed calls retain shared PCM and choose mono plus `LimitToUnit` peak policy before resampling at the processor rate. Legacy calls decode through shared utilities first. Oversized recording windows and native errors fail explicitly. The first step runs the uncached decoder and the next ones the cached one, when its cache matches (`load_audio_package`).

- [`moonshine.rs`](./stt/families/moonshine.rs), [`whisper.rs`](./stt/families/whisper.rs): the two speech-to-text families. Moonshine reads the raw 16 kHz waveform, without a spectrogram.

### B. Registered ONNX TTS Engine (`src/audio/tts/`)
- [`tts_router.rs`](./tts/tts_router.rs):
  - **Logic:** High-level router adapts legacy/typed inputs, uses shared reading preparation, detects family variant, validates inventory, executes model family pipelines, sanitizes PCM output and encodes base64 WAV URIs. Whole words stay intact; a single oversized word remains subject to the model's native token guard.
  - **Pronunciation normalization:** Abugida files can opt into canonical Unicode normalization with `normalize_unicode`; Hindi enables it so canonical-equivalent nukta spellings reach the same pronunciation keys. Other rule files keep their existing behavior. Regression inputs live in test-only `data/pronunciation_tests.json`.
- [`family_adapter.rs`](./tts/family_adapter.rs):
  - **Logic:** Pre-boot asset inventory validator and priority family detector checking `model_registry.json`, `model_manifest.json`, and ONNX session signature inputs.
- [`manifest_loader.rs`](./tts/manifest_loader.rs):
  - **Logic:** Parses manifest JSON configs to dynamically determine model sample rates (22.05kHz, 24kHz, 44.1kHz), mel channels, and token offsets.
- [`phoneme_map.rs`](./tts/phoneme_map.rs):
  - **Logic:** IPA & G2P phoneme-to-ID lookup mapper for VITS/Piper models.
- [`g2p.rs`](./tts/g2p.rs):
  - **Logic:** Rule-based and lexicon-assisted Grapheme-to-Phoneme converter.
- [`reading.rs`](./tts/reading.rs):
  - **Logic:** Data-owned spoken symbols, content-preserving parenthetical boundaries, word-preserving chunks and a shared PCM join that bounds quiet boundary padding relative to chunk gain and adds missing quiet samples.
- [`phrasing.rs`](./tts/phrasing.rs):
  - **Logic:** How much of a sentence one run of the voice gets, from the measured speed of this machine.
- [`word_times.rs`](./tts/word_times.rs):
  - **Logic:** When each word of the text is heard, from the frames the voice predicts for its tokens.
- [`audio_stream.rs`](./tts/audio_stream.rs): hands a voice's audio on while the rest is still being made.
- [`vocoder.rs`](./tts/vocoder.rs):
  - **Logic:** Native WAV encoder constructing standard PCM RIFF headers from float32 audio buffers.
- [`neural_vocoder.rs`](./tts/neural_vocoder.rs):
  - **Logic:** Executes HiFi-GAN / Vocos neural vocoder ONNX graphs converting mel-spectrogram matrices into PCM audio waveforms.
- [`capabilities.rs`](./tts/capabilities.rs):
  - **Logic:** `discover(dir)` reports what a TTS model folder offers without opening an inference session: its languages, `language_control` (`explicit`: the caller picks a language; `auto`: taken from the text) and how voices come (`preset`, `embedded`, `generated`, `reference_source`, `reference_profile`). `validate_language_control` refuses a language request a model cannot honour. Read through `cluaiz_runtime` (`onnx_host.rs` `tts_capabilities`, `speech_host.rs`), which `audio.voices` / `audio.languages` call.
- [`languages.rs`](./tts/languages.rs):
  - **Logic:** The text's language from its script (`script_language`), a voice's language from its file name (`data/languages.json`), the voices in a model folder (`list_voices`) and the voice to use for a language (`voice_for_language`).
- [`romanized.rs`](./tts/romanized.rs):
  - **Logic:** A language written in English letters (Hindi as Hinglish) is rewritten into its own script before G2P, so its own rules and voice say it. One file per language in `data/transliteration/`: the standard letter chart plus `spellings` for words people write differently (hamara → हमारा). Syllable languages use a `syllables` table (Pinyin → Zhuyin, Romaji → kana).
  - **Flow:** Decided per sentence: known words count fully, non-English words partly; when that evidence outweighs the sentence's English words, its native words are rewritten and real English words stay English ("Large Language Model"). Otherwise the sentence is left as it is.
  - **Why:** English rules on Hinglish sound wrong; rewriting everything would break English terms. The decision is data and counts, with no word list in Rust.
- [`numbers.rs`](./tts/numbers.rs) + [`rbnf.rs`](./tts/rbnf.rs):
  - **Logic:** Numbers said as words before G2P ("₹300" → "तीन सौ रुपये", "2026" → "two thousand twenty-six"). One file per language in `data/numbers/` (embedded at build time); a language without one uses English. `rbnf.rs` runs CLDR rule-based number format rules (the data ICU and Android use): `←←` / `→→` quotient and remainder, other rule sets, optional `[…]` parts and plural forms.
- [`ipa_dictionary.rs`](./tts/ipa_dictionary.rs):
  - **Logic:** Word → IPA pronunciation dictionaries for phoneme models. Never shipped: the first time a language is needed, its file is downloaded from the source at the commit pinned in `data/lexicon_sources.json`, checked against size and SHA-256, and compiled to `<cluaiz home>/data/lexicons/<file>-<sha>.bin`; later loads need no network. A language whose license does not allow use is `enabled: false` and never fetched.
- [`phoneme_sets.rs`](./tts/phoneme_sets.rs):
  - **Logic:** Dictionary IPA → the symbols a model was trained on (Kokoro speaks misaki symbols, Piper espeak-ng IPA with stress on the vowel). `data/phoneme_sets.json` describes each set and how to recognise a model that uses it; `converter_for(model_dir, lang)` picks one. `stressed_vowels` splits a vowel the dictionary writes with one symbol: the English file has ə in both "truck" and "about" (7,488 of its 125,927 words have it stressed), the models have ʌ and ə. `word_endings` gives the sound of "'s".
  - **Joined words:** a word that is not in the dictionary is said from its pieces (`ipa_from_pieces` in `g2p.rs`); a hyphen, dot or slash inside it is silent, a long dash is a short pause. Without this "forty-two" and "p.m." reached the model as letters. Measured with Kokoro and a Whisper small transcript of 16 sentences (110 words): 30 wrong words before, 1 after.
- [`flow_matching.rs`](./tts/flow_matching.rs):
  - **Logic:** `FlowMatchingSampler`: the ODE sampler that runs a flow-matching estimator graph step by step to produce mel features (used by the Matcha family).

### C. 8 Model Family Handlers (`src/audio/tts/families/`)
- [`logger.rs`](./tts/families/logger.rs): step logs of the multi-stage families, through the engine logger at debug level; only counts and shapes, never the text being spoken.
- [`kokoro.rs`](./tts/families/kokoro.rs):
  - **Logic:** Family 2 (Kokoro-82M). Loads voice style vector `.bin` matrices (`[1, 256]`) and passes phoneme IDs through `model_uint8.onnx`.
- [`vits_piper.rs`](./tts/families/vits_piper.rs):
  - **Logic:** Family 1 (Piper/VITS). Inserts inter-phoneme zero-padding (`token 0`) for acoustic alignment and executes single-stage end-to-end variational inference.
- [`supertonic.rs`](./tts/families/supertonic.rs):
  - **Logic:** Family 3 (Supertonic-3). Runs 4-stage pipeline (Text Encoder -> Duration Predictor -> 8-step Euler ODE Denoising Loop -> Vocoder). Uses linear duration interpolation across token boundaries to eliminate 2-3x word repetition.
- [`chatterbox.rs`](./tts/families/chatterbox.rs):
  - **Logic:** Family 7 (Chatterbox Turbo). Runs 4-stage multi-codec pipeline. Uses clean reference speech embedding extraction and top-p temperature-scaled logit decoding (0.7) with repetition penalty (1.2) to eliminate static burning noise.
- [`cosyvoice.rs`](./tts/families/cosyvoice.rs):
  - **Logic:** Family 6 (CosyVoice2). Extracts speaker embeddings via `campplus.onnx` and dynamically maps all 6 required flow estimator input tensors (`prompt_token`, `prompt_speech`, `embedding`, `len`, `token_ids`) before feeding `hift.onnx` vocoder.
- [`audio8.rs`](./tts/families/audio8.rs):
  - **Files in `audio8/`:** `package.rs` reads the dimensions and assets of the upstream valid-prefix FP16 export (never guessed KV tensors); `cache.rs` owns the KV cache (size check, feeds, update of only the evaluated positions, reset); `steps.rs` runs the Slow AR and Fast AR steps; `sampling.rs` applies the upstream nucleus/rank filter before temperature, then exponential-race sampling; `output.rs` decodes codec windows into audio parts; `tests.rs` tests them. Adapted from Edge0-AI/Audio8_TTS@07e40f5 (Apache-2.0).
  - **Runtime:** The typed package owner loads the declared Slow AR, Fast AR and codec sessions once, requesting `ORT_ENABLE_ALL` optimization like the reference runtime (ORT Level3 alone is not equivalent). `audio8/` validates the FP16 valid-prefix manifest, uses the actual tokenizer and processor prompt protocol, samples logits and updates only the evaluated cache positions. Codebooks are generated by the model, never fabricated. No-reference synthesis and package-local `meta.json`/uint16 or int64 `codes.npy` references have separate prompt paths. Guarded rolling codec windows feed the shared tempo processor and WAV parts, followed by their whole utterance. Missing assets, incompatible layouts, invalid references, failed/cancelled output and exhausted context error. Broader listening quality and other exported topologies remain unverified; see the speech API's package requirements.
- [`matcha.rs`](./tts/families/matcha.rs):
  - **Logic:** Family 5 (Matcha/LuxTTS). Executes 2-stage flow matching pipeline (`text_encoder_int8` -> `fm_decoder_int8` ODE loop -> `vocos.bin` / neural vocoder). Uses rank-1 unit slice tensor mapping for ORT scalar inputs.
- [`omnivoice.rs`](./tts/families/omnivoice.rs):
  - **Logic:** Family 8 (OmniVoice GenAI). Executes multi-head audio decoder (`audio_embeddings_encoder` -> 28-layer `llm_decoder` KV-cache -> `audio_heads_decoder` -> 8-codebook argmax decoding).

---

## Failure and recovery
- **Invalid Output PCM Buffer:** `sanitize_audio_pcm` checks generated float32 samples for `NaN` or `Infinite` values and aborts synthesis to prevent speaker buzzing/clipping damage.
- **Low Signal Noise Amplification:** If max amplitude is below `0.01`, peak scaling is skipped to avoid multiplying background neural floating-point noise into blowing air sound ("fhoor fhoor").
- **Asset Inventory Failure:** `validate_package_inventory` checks required ONNX sub-components before allocating GPU/RAM session memory and returns `PackageContractException`.

## Tests

Part of the `onnx-engine` tests (71 unit, 11 ignored; not run on 2026-11-21, native build). Pending items: [`onnx/README.md`](../../README.md#pending).
