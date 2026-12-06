use super::*;

// Made-up keys in the generated format; none is a real key
const FIRST: &str = "sk-cluaiz-test0000aaaa1111";
const SECOND: &str = "sk-cluaiz-test0000bbbb2222";
const SAME_END: &str = "sk-cluaiz-test0000cccc2222";

fn now() -> DateTime<Utc> {
    parse_expiry("2026-12-06T12:00:00Z").unwrap()
}

fn auth(keys: &[&str], storage: KeyStorage) -> ApiAuth {
    let tokens = keys.iter().enumerate().map(|(i, k)| ApiToken::new(&format!("key{}", i + 1), k, storage, now())).collect();
    ApiAuth { required: false, tokens }
}

#[test]
fn a_hashed_key_keeps_only_the_sha256_and_a_hint_and_still_matches() {
    let keys = auth(&[FIRST], KeyStorage::Hash);
    let stored = &keys.tokens[0];
    assert_eq!(stored.token, None);
    assert_eq!(stored.hash.as_deref(), Some(hash_key(FIRST).as_str()));
    assert_eq!(stored.hint, "sk-cluaiz-…1111");
    let saved = serde_json::to_string(&keys).unwrap();
    assert!(!saved.contains(FIRST), "the key itself is never written");
    assert_eq!(keys.name_of(FIRST), Some("key1"));
    assert_eq!(keys.name_of(SECOND), None);
    // Known SHA-256 of "abc"
    assert_eq!(hash_key("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn plain_and_hashed_keys_live_side_by_side_and_hash_all_converts_plain_ones() {
    let mut keys = auth(&[FIRST], KeyStorage::Plain);
    keys.add(ApiToken::new("ci-bot", SECOND, KeyStorage::Hash, now())).unwrap();
    assert_eq!((keys.name_of(FIRST), keys.name_of(SECOND)), (Some("key1"), Some("ci-bot")));
    assert_eq!(keys.hash_all(), 1);
    assert_eq!(keys.hash_all(), 0, "a second run changes nothing");
    assert!(keys.tokens.iter().all(|t| t.token.is_none() && t.hash.is_some()));
    assert_eq!(keys.name_of(FIRST), Some("key1"));
}

#[test]
fn a_plain_key_file_from_before_hints_still_loads() {
    let keys: ApiAuth = serde_json::from_str(&format!(r#"{{"required":true,"tokens":[{{"name":"key1","token":"{FIRST}"}}]}}"#)).unwrap();
    assert_eq!(keys.tokens[0].shown_hint(), "sk-cluaiz-…1111");
    assert_eq!(keys.name_of(FIRST), Some("key1"));
    assert!(serde_json::from_str::<ApiAuth>(r#"{"tokens":[{"name":"a","token":"x","other":1}]}"#).is_err());
}

#[test]
fn expiry_is_checked_and_a_broken_date_counts_as_expired() {
    let mut key = ApiToken::new("a", FIRST, KeyStorage::Hash, now());
    assert!(!key.is_expired(now()), "no expiry: never expires");
    key.expires_at = Some("2026-12-06T11:59:59Z".into());
    assert!(key.is_expired(now()));
    key.expires_at = Some("2026-12-07".into());
    assert!(!key.is_expired(now()));
    key.expires_at = Some("tomorrow".into());
    assert!(key.is_expired(now()));
    assert_eq!(key.public(None, now())["expired"], true);
}

#[test]
fn the_public_view_never_holds_the_key_or_its_hash() {
    for storage in [KeyStorage::Plain, KeyStorage::Hash] {
        let key = ApiToken::new("a", FIRST, storage, now());
        let shown = key.public(Some("2026-12-06T12:00:00Z"), now()).to_string();
        assert!(!shown.contains(FIRST) && !shown.contains(&hash_key(FIRST)), "{shown}");
        assert!(shown.contains("sk-cluaiz-…1111"));
    }
}

#[test]
fn keys_are_found_by_position_name_key_or_hint() {
    let mut keys = auth(&[FIRST, SECOND], KeyStorage::Hash);
    assert_eq!(keys.position(" 2 "), Ok(1));
    assert_eq!(keys.position("0"), Err("Token index out of range"));
    assert_eq!(keys.position("key1"), Ok(0));
    assert_eq!(keys.position(SECOND), Ok(1));
    assert_eq!(keys.position("sk-****1111"), Ok(0));
    assert_eq!(keys.position("sk-cluaiz-…2222"), Ok(1));
    assert_eq!(keys.position("sk-••••222"), Err("Masked token must have at least 4 visible trailing characters"));
    assert_eq!(keys.position("   "), Err("Target token identifier cannot be empty"));
    keys.add(ApiToken::new("same", SAME_END, KeyStorage::Plain, now())).unwrap();
    assert!(keys.position("sk-****2222").is_err(), "a shared hint removes nothing");
    assert_eq!(keys.remove_token("key1").unwrap().name, "key1");
    assert_eq!(keys.tokens.len(), 2);
}

#[test]
fn names_are_checked_and_the_old_string_format_is_detected() {
    let mut keys = auth(&[FIRST], KeyStorage::Plain);
    assert_eq!(keys.next_name(), "key2");
    assert_eq!(keys.add(ApiToken::new("key1", SECOND, KeyStorage::Plain, now())), Err("A key with this name exists already"));
    assert_eq!(keys.add(ApiToken::new("bad name", SECOND, KeyStorage::Plain, now())), Err("A key name is 1 to 40 letters, digits, - or _"));
    assert!(has_unnamed_tokens(r#"{"api_auth":{"required":true,"tokens":["sk-cluaiz-x"]}}"#));
    assert!(!has_unnamed_tokens(r#"{"api_auth":{"required":true,"tokens":[{"name":"key1","token":"sk-cluaiz-x"}]}}"#));
}

#[test]
fn sanitize_drops_records_without_a_usable_key() {
    let mut keys = auth(&[FIRST], KeyStorage::Plain);
    keys.tokens.push(ApiToken { token: Some("short".into()), ..ApiToken::new("b", "x", KeyStorage::Plain, now()) });
    keys.tokens.push(ApiToken { hash: Some("nothex".into()), ..ApiToken::new("c", "x", KeyStorage::Hash, now()) });
    keys.sanitize_tokens();
    assert_eq!(keys.tokens.len(), 1);
}
