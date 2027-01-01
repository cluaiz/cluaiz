use super::*;

#[test]
fn changes_of_one_user_at_the_same_time_all_stay() -> Result<()> {
    if !super::super::test_home::run("memory::directory::joined_tests::changes_of_one_user_at_the_same_time_all_stay")? { return Ok(()); }
    // A new user's first requests come together
    for round in 0..40 {
        let id = format!("u_new{round}");
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for n in 0..4 {
                let (id, start) = (&id, &start);
                scope.spawn(move || { start.wait(); ensure_user(id).expect("user"); note_joined(id, &format!("org_{n}")).expect("joined"); });
                scope.spawn(move || { start.wait(); note_joined(id, "org_same").expect("joined"); });
            }
        });
        let mut joined = user(&id)?.context("user")?.joined;
        joined.sort();
        assert_eq!(joined, ["org_0", "org_1", "org_2", "org_3", "org_same"], "round {round}");
    }
    assert!(update_user("../escape", |_| {}).is_err() && note_joined("../escape", "org_x").is_err());
    Ok(())
}

#[test]
fn a_removed_organisation_leaves_nothing_for_a_later_one_of_its_id() -> Result<()> {
    if !super::super::test_home::run("memory::directory::joined_tests::a_removed_organisation_leaves_nothing_for_a_later_one_of_its_id")? { return Ok(()); }
    for id in ["org_team", "org_other"] {
        save_org(&Org { id: id.into(), owner: "u_ravi".into(), members: vec![Member::new("u_sita", "member")], ..Default::default() })?;
        note_joined("u_sita", id)?;
    }
    note_joined("u_sita", "org_u_sita")?;
    update_user("u_sita", |user| user.active_org = Some("org_team".into()))?;
    remove_org("org_team")?;
    let sita = user("u_sita")?.context("user")?;
    assert_eq!((sita.active_org, sita.joined), (None, vec!["org_other".to_string()]), "her own Personal is not noted");
    Ok(())
}
