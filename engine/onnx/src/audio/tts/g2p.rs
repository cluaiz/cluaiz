use crate::audio::tts::family_adapter::TtsFamily;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

type Lexicon = Arc<HashMap<String, String>>;

/// Dynamically process and normalize text for any TTS architecture family
/// using model directory manifest assets (`lexicon.txt`, `dict_*.json`).
///
/// Enforces 100% Zero-Hardcoding Law: Dynamic lexicon files are read dynamically from disk.
/// All 8 TTS families and 300+ languages execute through this single universal pipeline.
pub fn process_text_for_family(text: &str, family: &TtsFamily, model_dir: &Path) -> String {
    process_text_for_family_with_lang(text, family, model_dir, None)
}

/// Process and normalize text in the voice's language (`lang_override`), else the model's.
/// Words the voice's language does not write (English inside Hindi text) keep the model's dictionary.
pub fn process_text_for_family_with_lang(
    text: &str,
    _family: &TtsFamily,
    model_dir: &Path,
    lang_override: Option<&str>,
) -> String {
    let model_lang = get_model_language(model_dir);
    let voice_lang = lang_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .unwrap_or_else(|| model_lang.clone());
    lexicon_text_to_ipa(text, model_dir, &voice_lang, &model_lang)
}

/// The pronunciation dictionary for `lang`, built once per model folder and language. The model's
/// own language also takes the model folder's lexicon files; a voice's other language only its
/// downloaded dictionary. Switching to another model folder drops the previous folder's dictionaries.
fn lexicon(model_dir: &Path, lang: &str, model_lang: &str) -> Lexicon {
    static LEXICONS: Mutex<Option<HashMap<(PathBuf, String), Lexicon>>> = Mutex::new(None);
    let mut guard = LEXICONS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    cache.retain(|(dir, _), _| dir == model_dir);
    let key = (model_dir.to_path_buf(), lang.to_owned());
    if let Some(found) = cache.get(&key) {
        return found.clone();
    }
    let built = Arc::new(build_lexicon(model_dir, lang, lang == model_lang));
    cache.insert(key, built.clone());
    built
}

/// Dynamically resolve model language code from config.json or any sibling JSON manifest file
pub(crate) fn get_model_language(model_dir: &Path) -> String {
    declared_model_language(model_dir).or_else(|| {
        let name = model_dir.file_name()?.to_str()?.to_lowercase();
        name.split(['-', '_', ' ']).find(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_lowercase())).map(str::to_owned)
    }).unwrap_or_else(|| "en-us".to_owned())
}

/// Explicit package language only; discovery must not advertise the synthesis fallback as fact.
pub(super) fn declared_model_language(model_dir: &Path) -> Option<String> {
    if let Ok(entries) = fs::read_dir(model_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if (ext == "json" || name.ends_with(".onnx.json"))
                    && name != "tokenizer.json"
                    && name != "tokenizer_config.json"
                    && name != "voices.json"
                    && name != "hf_metadata.json"
                {
                    if let Ok(content) = fs::read_to_string(&path) {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                            // 1. Priority 1: Direct espeak voice tag (e.g. "hi", "en-us", "fr-fr", "de", "es", "ar")
                            if let Some(voice) =
                                json.pointer("/espeak/voice").and_then(|v| v.as_str())
                            {
                                let v = voice.trim();
                                if !v.is_empty() {
                                    return Some(v.to_lowercase());
                                }
                            }
                            // 2. Priority 2: Language code (e.g. "hi_IN", "en_US", "fr_FR", "de_DE", "zh_CN")
                            if let Some(code) =
                                json.pointer("/language/code").and_then(|v| v.as_str())
                            {
                                let c = code.trim();
                                if !c.is_empty() {
                                    return Some(c.to_lowercase().replace('_', "-"));
                                }
                            }
                            // 3. Priority 3: Language family/name (e.g. "hi", "en", "fr")
                            if let Some(family) =
                                json.pointer("/language/family").and_then(|v| v.as_str())
                            {
                                let f = family.trim();
                                if !f.is_empty() {
                                    return Some(f.to_lowercase());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

/// Builds the dictionary for `lang`; with `model_files`, also the model directory's lexicon assets
/// (`lexicon.txt`, `lexicon_en.txt`, `dict_en.json`, `ipa_dict.json`, etc.).
fn build_lexicon(model_dir: &Path, lang: &str, model_files: bool) -> HashMap<String, String> {
    let candidates = [
        model_dir.join("lexicon.txt"),
        model_dir.join("lexicon_en.txt"),
        model_dir.join("dict_en.json"),
        model_dir.join("voices").join("ipa_dict.json"),
        model_dir.join("ipa_dict.json"),
        model_dir.join("dict_hi.json"),
        model_dir.join("dict_es.json"),
        model_dir.join("dict_fr.json"),
    ];

    // 0. The language's pronunciation dictionary (downloaded on first use); the model's own data
    //    below overrides it. Dictionary copies older engines left in the model folder are moved out.
    //    Its plain IPA is rewritten into the symbols this model was trained on.
    if model_files {
        super::ipa_dictionary::retire_engine_lexicons(model_dir);
    }
    let mut combined_dict = super::ipa_dictionary::load_language_lexicon(lang);
    if let Some(converter) = super::phoneme_sets::converter_for(model_dir, lang)
        .filter(|_| !combined_dict.is_empty())
    {
        for ipa in combined_dict.values_mut() {
            *ipa = converter.convert(ipa);
        }
        tracing::info!(
            "🔤 [G2P Router] Dictionary rewritten into the model's '{}' phoneme symbols",
            converter.name()
        );
    }
    if !model_files {
        return combined_dict;
    }

    // 1. Parse phoneme_map metadata directly from model config JSON files
    if let Ok(entries) = fs::read_dir(model_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext == "json" || name.ends_with(".onnx.json") {
                    if let Ok(content) = fs::read_to_string(&path) {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                            if let Some(pmap) = val.get("phoneme_map").and_then(|v| v.as_object()) {
                                let mut count = 0;
                                for (k, v) in pmap {
                                    if let Some(target) = v.as_str() {
                                        combined_dict.insert(k.to_lowercase(), target.to_string());
                                        count += 1;
                                    } else if let Some(arr) = v.as_array() {
                                        let items: Vec<String> = arr
                                            .iter()
                                            .filter_map(|i| i.as_str().map(|s| s.to_string()))
                                            .collect();
                                        if !items.is_empty() {
                                            combined_dict.insert(k.to_lowercase(), items.join(" "));
                                            count += 1;
                                        }
                                    }
                                }
                                if count > 0 {
                                    tracing::debug!(
                                        "📖 [G2P Router] Loaded {} phoneme_map entries from header {:?}",
                                        count,
                                        path.file_name().unwrap_or_default()
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Parse candidate lexicon files (lexicon.txt, dict_en.json, ipa_dict.json)
    for path in &candidates {
        if !path.exists() {
            continue;
        }

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

        if ext == "json" {
            if let Ok(content) = fs::read_to_string(path) {
                if let Ok(dict) = serde_json::from_str::<HashMap<String, String>>(&content) {
                    tracing::debug!(
                        "📖 [G2P Router] Loaded {} dynamic JSON lexicon entries from {:?}",
                        dict.len(),
                        path.file_name().unwrap_or_default()
                    );
                    combined_dict.extend(dict);
                }
            }
        } else if ext == "txt" {
            if let Ok(content) = fs::read_to_string(path) {
                let mut count = 0;
                for line in content.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 {
                        let word = parts[0].to_lowercase();
                        let ipa = parts[1..].join(" ");
                        combined_dict.insert(word, ipa);
                        count += 1;
                    }
                }
                tracing::debug!(
                    "📖 [G2P Router] Loaded {} dynamic lexicon.txt entries from {:?}",
                    count,
                    path.file_name().unwrap_or_default()
                );
            }
        }
    }

    combined_dict
}

/// Convert input text using dynamic lexicon assets or clean word fallback.
///
/// A word is looked up in the voice language's dictionary, then read by that language's rules when
/// it writes the word's script; a word it does not write (English in Hindi text) uses the model
/// language's dictionary. Other scripts use their default rules, then dictionary pieces.
fn lexicon_text_to_ipa(text: &str, model_dir: &Path, voice_lang: &str, model_lang: &str) -> String {
    let clean_text = text.to_lowercase();
    let words: Vec<&str> = clean_text.split_whitespace().collect();

    let voice_dict = lexicon(model_dir, voice_lang, model_lang);
    let same_language = voice_lang == model_lang;
    // The model language's dictionary, loaded only when a word needs it
    let mut model_dict: Option<Lexicon> = same_language.then(|| voice_dict.clone());

    let mut output_phonemes = Vec::new();
    let (mut known, mut unknown) = (0usize, 0usize);

    for word in words {
        let clean_word = word.trim_matches(|c: char| {
            c.is_ascii_punctuation() || ('\u{2000}'..='\u{206F}').contains(&c)
        });
        if clean_word.is_empty() {
            output_phonemes.push(word.to_string());
            continue;
        }

        let start = clean_word.as_ptr() as usize - word.as_ptr() as usize;
        let end = start + clean_word.len();
        let leading = &word[..start];
        let trailing = &word[end..];

        // 1. Try lexicon lookup for the clean word
        // "don’t" is in the dictionaries as "don't"
        let plain_word = clean_word.replace('\u{2019}', "'");
        let find = |dict: &Lexicon| dict.get(clean_word).or_else(|| dict.get(&plain_word)).cloned();
        let mut lookup = find(&voice_dict);
        if lookup.is_none()
            && !same_language
            && !super::rules_g2p::has_rules_for(clean_word, voice_lang)
        {
            let dict = model_dict.get_or_insert_with(|| lexicon(model_dir, model_lang, model_lang));
            lookup = find(dict);
        }
        let ipa = match lookup {
            Some(lookup_ipa) => {
                known += 1;
                lookup_ipa
            }
            None => {
                unknown += 1;
                // Letter-to-sound rules for its script, else dictionary pieces, else as written
                super::rules_g2p::word_to_ipa(clean_word, voice_lang)
                    .map(|(ipa, lang)| convert_for_model(model_dir, lang, &ipa))
                    .or_else(|| ipa_from_pieces(&plain_word, &voice_dict, voice_lang))
                    .or_else(|| {
                        let dict = model_dict
                            .get_or_insert_with(|| lexicon(model_dir, model_lang, model_lang));
                        ipa_from_pieces(&plain_word, dict, model_lang)
                    })
                    .unwrap_or_else(|| clean_word.to_string())
            }
        };
        // 2. Re-attach punctuation
        let mut reconstructed = String::new();
        if !leading.is_empty() {
            reconstructed.push_str(leading);
        }
        reconstructed.push_str(&ipa);
        if !trailing.is_empty() {
            reconstructed.push_str(trailing);
        }
        output_phonemes.push(reconstructed);
    }

    // Counts only: the text being spoken is never logged
    tracing::debug!("🔤 [G2P Router] {known} words from the lexicon, {unknown} not in it (said from dictionary pieces or as written)");

    if output_phonemes.is_empty() {
        clean_text
    } else {
        output_phonemes.join(" ")
    }
}

/// Rule output (espeak-style IPA in `lang`) rewritten into this model's symbols. Converters are
/// built once per model folder and language.
fn convert_for_model(model_dir: &Path, lang: &str, ipa: &str) -> String {
    type Converters = HashMap<(PathBuf, String), Option<super::phoneme_sets::Converter>>;
    static CONVERTERS: std::sync::Mutex<Option<Converters>> = std::sync::Mutex::new(None);
    let Ok(mut guard) = CONVERTERS.lock() else {
        return ipa.to_owned();
    };
    guard
        .get_or_insert_with(HashMap::new)
        .entry((model_dir.to_path_buf(), lang.to_owned()))
        .or_insert_with(|| super::phoneme_sets::converter_for(model_dir, lang))
        .as_ref()
        .map_or_else(|| ipa.to_owned(), |c| c.convert(ipa))
}

/// Cost of covering part of an unknown word with one dictionary entry of `chars` letters: whole
/// words are cheap, two-letter pieces dearer, single letters (spelled out) the last resort.
fn piece_cost(chars: usize) -> usize {
    match chars {
        0 => usize::MAX,
        1 => 6,
        2 => 3,
        _ => 1,
    }
}

/// A word missing from the dictionary, said as the cheapest split into words that are in it
/// ("unbelievably" → "un" + "believably"; an unknown name falls back to letters). None when no
/// split covers it (e.g. a script the dictionary has no letters for). A sign inside the word is not
/// said ("forty-two" → "forty" + "two"), a long dash is a short pause, and an ending has its own
/// sound ("lamp's").
fn ipa_from_pieces(word: &str, dict: &HashMap<String, String>, lang: &str) -> Option<String> {
    if let Some((stem, sounds)) = super::phoneme_sets::word_ending(word, lang) {
        let stem = dict.get(stem).cloned().or_else(|| ipa_from_pieces(stem, dict, lang))?;
        let last = stem.chars().last()?;
        let (_, sound) = sounds.iter().find(|(after, _)| after.is_empty() || after.contains(last))?;
        return Some(stem + sound);
    }
    let piece = |part: &str| -> Option<(usize, &str)> {
        if let Some(ipa) = dict.get(part) {
            return Some((piece_cost(part.chars().count()), ipa.as_str()));
        }
        let mut chars = part.chars();
        match (chars.next()?, chars.next()) {
            ('\u{2013}' | '\u{2014}', None) => Some((0, ", ")),
            (c, None) if c.is_ascii_punctuation() || ('\u{2000}'..='\u{206F}').contains(&c) => Some((0, "")),
            _ => None,
        }
    };
    let bounds: Vec<usize> = word
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(word.len()))
        .collect();
    let n = bounds.len() - 1;
    // best[j] = (cost, start index) of the cheapest cover of the first j characters
    let mut best: Vec<Option<(usize, usize)>> = vec![None; n + 1];
    best[0] = Some((0, 0));
    for j in 1..=n {
        for i in 0..j {
            let (Some((cost, _)), Some((more, _))) = (best[i], piece(&word[bounds[i]..bounds[j]])) else {
                continue;
            };
            let total = cost.saturating_add(more);
            if best[j].map_or(true, |(c, _)| total < c) {
                best[j] = Some((total, i));
            }
        }
    }
    best[n]?;
    let mut pieces = Vec::new();
    let mut j = n;
    while j > 0 {
        let (_, i) = best[j]?;
        pieces.push(piece(&word[bounds[i]..bounds[j]])?.1);
        j = i;
    }
    pieces.reverse();
    Some(pieces.concat())
}

/// Convert input text into token IDs using dynamic manifest symbol maps.
pub fn text_to_token_ids_fallback(
    text: &str,
    manifest: &crate::audio::tts::TtsModelManifest,
) -> Vec<i64> {
    let mut ids = Vec::new();

    if let Some(ref pmap) = manifest.phoneme_id_map {
        for ch in text.chars() {
            let s = ch.to_string();
            if let Some(&id) = pmap.get(&s) {
                ids.push(id);
            } else if let Some(&id) = pmap.get(&s.to_lowercase()) {
                ids.push(id);
            }
        }
    } else if let Some(ref tmap) = manifest.tokens_map {
        for ch in text.chars() {
            let s = ch.to_string();
            if let Some(&id) = tmap.get(&s) {
                ids.push(id);
            } else if let Some(&id) = tmap.get(&s.to_lowercase()) {
                ids.push(id);
            }
        }
    }

    if ids.is_empty() {
        ids = text.chars().map(|c| c as i64).collect();
    }

    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(word: &str) -> Option<String> {
        let dict = [("forty", "fˈɔɹti"), ("two", "tˈu"), ("lamp", "lˈæmp"), ("bus", "bˈʌs"), ("order", "ˈɔɹdɜɹ"), ("p", "pˈi"), ("m", "ˈɛm")]
            .map(|(word, ipa)| (word.to_owned(), ipa.to_owned()));
        ipa_from_pieces(word, &HashMap::from(dict), "en-us")
    }

    #[test]
    fn a_joined_word_is_said_as_its_words() {
        assert_eq!(said("forty-two").as_deref(), Some("fˈɔɹtitˈu"));
        assert_eq!(said("p.m").as_deref(), Some("pˈiˈɛm"));
        assert_eq!(said("lamp/order").as_deref(), Some("lˈæmpˈɔɹdɜɹ"));
        assert_eq!(said("lamp\u{2014}order").as_deref(), Some("lˈæmp, ˈɔɹdɜɹ"));
        assert_eq!(said("लैंप"), None);
    }

    #[test]
    fn an_ending_takes_the_sound_of_the_word_before_it() {
        assert_eq!(said("lamp's").as_deref(), Some("lˈæmps"));
        assert_eq!(said("order's").as_deref(), Some("ˈɔɹdɜɹz"));
        assert_eq!(said("bus's").as_deref(), Some("bˈʌsɪz"));
        assert_eq!(said("forty-two's").as_deref(), Some("fˈɔɹtitˈuz"));
    }
}
