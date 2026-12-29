//! Fields that a later version added to a saved record.
//!
//! An Engine that reads such a record and writes it again must not lose them. A record type keeps them
//! in a field of its own:
//!
//! ```ignore
//! #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
//! pub later: cluaiz_core::Later,
//! ```
//!
//! Only what is written to a store holds them: the store writes inside [`saved`]. Everywhere else, an API answer
//! above all, they are left out, because this version cannot say what they mean or who may see them.

use serde::{Serialize, Serializer};
use std::cell::Cell;

pub type Later = serde_json::Map<String, serde_json::Value>;

thread_local! {
    static SAVING: Cell<bool> = const { Cell::new(false) };
}

/// `serialize_with` of the field that keeps them
pub fn write<S: Serializer>(later: &Later, serializer: S) -> Result<S::Ok, S::Error> {
    if SAVING.get() { later.serialize(serializer) } else { Later::new().serialize(serializer) }
}

/// Runs `write`, which serializes a record for a store: the fields of a later version are written too, those of the
/// records inside it included
pub fn saved<T>(write: impl FnOnce() -> T) -> T {
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            SAVING.set(self.0);
        }
    }
    let _before = Before(SAVING.replace(true));
    write()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Inner {
        name: String,
        #[serde(flatten, serialize_with = "write")]
        later: Later,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Outer {
        count: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        inner: Vec<Inner>,
        #[serde(flatten, serialize_with = "write")]
        later: Later,
    }

    #[test]
    fn fields_of_a_later_version_are_written_to_a_store_and_left_out_of_an_answer() {
        let text = r#"{"count":18446744073709551615,"inner":[{"name":"a","team":{"id":7}}],"share":["x",1.5,null]}"#;
        let record: Outer = serde_json::from_str(text).unwrap();
        assert_eq!(saved(|| serde_json::to_string(&record)).unwrap(), text);
        assert_eq!(serde_json::to_string(&record).unwrap(), r#"{"count":18446744073709551615,"inner":[{"name":"a"}]}"#);
        // Also after a write that failed half way
        let _ = std::panic::catch_unwind(|| saved(|| panic!("stop")));
        assert!(!SAVING.get());
    }
}
