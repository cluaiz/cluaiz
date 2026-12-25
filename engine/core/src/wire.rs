//! Report words (`stop: "eos"`, `cause: "append"`, `unit: "tokens"`) are `&'static str` in the reports. A
//! report that comes from a model process (`cluaiz_runtime::runner`) is read back with these functions, which
//! keep one copy of each word for the life of the process.

use serde::{Deserialize, Deserializer};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// A word of a report. The name (not `&'static str`) is what lets serde read a field from any input.
pub type Word = &'static str;

/// Different words kept at most; the Engine has about 30
const MAX_WORDS: usize = 256;

fn keep(word: String) -> Word {
    static WORDS: Mutex<BTreeSet<Word>> = Mutex::new(BTreeSet::new());
    let mut words = WORDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = words.get(word.as_str()) {
        return known;
    }
    if words.len() >= MAX_WORDS {
        return "other";
    }
    let word: Word = Box::leak(word.into_boxed_str());
    words.insert(word);
    word
}

pub fn word<'de, D: Deserializer<'de>>(input: D) -> Result<Word, D::Error> {
    String::deserialize(input).map(keep)
}

pub fn optional_word<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Word>, D::Error> {
    Ok(Option::<String>::deserialize(input)?.map(keep))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_kept_once_and_the_number_of_words_is_bounded() {
        let first = keep("eos".into());
        assert!(std::ptr::eq(first, keep("eos".into())));
        for n in 0..2 * MAX_WORDS {
            keep(format!("word {n}"));
        }
        assert_eq!(keep("one too many".into()), "other");
        assert_eq!(keep("eos".into()), "eos");
    }
}
