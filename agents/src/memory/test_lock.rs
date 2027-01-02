use super::*;
use crate::memory::test_home::run;

const USER: &str = directory::LOCAL_USER;

#[test]
fn a_pin_is_digits_and_a_pattern_is_different_dots() {
    for (kind, secret, good) in [
        (Kind::Pin, "4821", true), (Kind::Pin, "482", false), (Kind::Pin, "1234567890123", false), (Kind::Pin, "48a1", false), (Kind::Pin, "४८२१", false),
        (Kind::Pattern, "14789", true), (Kind::Pattern, "147", false), (Kind::Pattern, "1471", false), (Kind::Pattern, "1470", false),
    ] {
        assert_eq!(check_form(kind, secret).is_ok(), good, "{kind:?} {secret}");
    }
    let code = new_code();
    assert_eq!((code.len(), plain_code(&code.to_lowercase())), (19, code.replace('-', "")));
}

#[test]
fn a_thing_is_named_by_its_kind_and_id() {
    assert_eq!(Thing::parse("chat:s_1"), Some(Thing::Chat("s_1".into())));
    for wrong in ["s_1", "chat:", "note:n1", "org: x"] { assert_eq!(Thing::parse(wrong), None, "{wrong}"); }
    assert_eq!(Thing::Org("org_a".into()).key("u_x"), "org:org_a@u_x");
}

#[test]
fn wrong_tries_wait_longer_and_longer_and_the_recovery_code_gives_a_new_pin() -> Result<()> {
    if !run("memory::lock::tests::wrong_tries_wait_longer_and_longer_and_the_recovery_code_gives_a_new_pin")? { return Ok(()); }
    assert!(matches!(check(USER, "4821"), Err(Refused::NoPin)));
    let code = set_up(USER, Kind::Pin, "4821")?;
    assert!(matches!(set_up(USER, Kind::Pin, "0000"), Err(Refused::HasPin)));
    let text = std::fs::read_to_string(path())?;
    assert!(!text.contains("4821") && !text.contains(&plain_code(&code)) && text.contains("$argon2id$"), "{text}");
    check(USER, "4821")?;
    for left in (1..FREE_TRIES).rev() { assert!(matches!(check(USER, "1111"), Err(Refused::Wrong { left: l }) if l == left)); }
    // Each wait is over before the next try
    let over = || changed(|book| { book.users.get_mut(USER).ok_or(Refused::NoPin)?.wait_until = 0; Ok(()) });
    for seconds in WAITS.into_iter().chain([3600]) {
        assert!(matches!(check(USER, "1111"), Err(Refused::Wait { seconds: s }) if s == seconds));
        assert!(matches!(check(USER, "4821"), Err(Refused::Wait { .. })), "the right PIN waits too");
        over()?;
    }
    let new = change(USER, Proof::Recovery(&code.to_lowercase()), Kind::Pattern, "14789")?.context("a new code")?;
    assert_ne!(new, code);
    over()?;
    assert!(matches!(check(USER, "4821"), Err(Refused::Wrong { .. })) && matches!(change(USER, Proof::Recovery(&code), Kind::Pin, "4821"), Err(Refused::Wrong { .. })));
    check(USER, "14789")?;
    assert_eq!((status(USER)?.kind, status(USER)?.wait_seconds), (Some(Kind::Pattern), 0));
    Ok(())
}

#[test]
fn an_unreadable_file_opens_nothing_and_is_not_written_over() -> Result<()> {
    if !run("memory::lock::tests::an_unreadable_file_opens_nothing_and_is_not_written_over")? { return Ok(()); }
    set_up(USER, Kind::Pin, "4821")?;
    changed(|book| { book.things.insert("chat:s_1".into(), Locked { by: USER.into(), at: String::new(), later: Default::default() }); Ok(()) })?;
    let header = SessionHeader { id: "s_1".into(), ..Default::default() };
    assert_eq!(of(&header, USER).map(|bar| bar.thing), Some(Thing::Chat("s_1".into())));
    std::thread::sleep(LOOK + Duration::from_millis(100));
    std::fs::write(path(), "{ broken")?;
    assert!(of(&header, USER).is_some(), "what was known counts");
    assert!(matches!(open(USER, &Thing::Chat("s_1".into()), "4821"), Err(Refused::Store(_))));
    assert_eq!(std::fs::read_to_string(path())?, "{ broken");
    Ok(())
}
