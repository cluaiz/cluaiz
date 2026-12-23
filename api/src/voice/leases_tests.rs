use super::{call::Packet, leases::*, session_tests::call};
use cluaiz_cep::TaskStore;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;
#[test]
fn lease_is_not_authorization() {
    let mut c = Calls::new(
        Arc::new(TaskStore::new(1, 60000, 60000)),
        3,
        3,
        Duration::from_secs(45),
    )
    .unwrap();
    let owner = call().owner().clone();
    let lease = c.start(owner.clone(), "once", [1; 32]).unwrap();
    assert!(c.start(owner.clone(), "once", [1; 32]).unwrap() == lease);
    assert!(matches!(
        c.start(owner.clone(), "once", [2; 32]),
        Err(Error::Conflict)
    ));
    let mut other = owner.clone();
    other.project = Some("other".into());
    assert!(c.access(&other, &lease).is_err());
    other = owner.clone();
    other.organization = "other".into();
    assert!(c.end(&other, &lease).is_err());
    other = owner.clone();
    other.principal = "other".into();
    assert!(c.access(&other, &lease).is_err());
    assert!(c
        .access(
            &owner,
            &Lease {
                client: Uuid::new_v4(),
                ..lease.clone()
            }
        )
        .is_err());
    assert!(c.start(owner.clone(), "twice", [1; 32]).is_err());
    c.end(&owner, &lease).unwrap();
    c.end(&owner, &lease).unwrap();
    assert!(c.access(&owner, &lease).is_err());
    assert!(c.start(owner, "twice", [1; 32]).is_ok());
}
#[test]
fn expiry_cancels_the_call_and_releases_capacity() {
    let mut c = Calls::new(
        Arc::new(TaskStore::new(1, 60000, 60000)),
        1,
        1,
        Duration::from_secs(45),
    )
    .unwrap();
    let owner = call().owner().clone();
    let lease = c.start(owner.clone(), "one", [1; 32]).unwrap();
    let Packet::Transcribe(turn, _) = c
        .access(&owner, &lease)
        .unwrap()
        .input(1, 1, &[1, 0], true)
        .unwrap()
    else {
        panic!()
    };
    c.reap(Instant::now() + Duration::from_secs(46));
    assert!(turn.cancelled());
    assert!(c.access(&owner, &lease).is_err());
    assert!(c.start(owner, "two", [1; 32]).is_ok());
}
#[test]
fn end_releases_only_slot_and_bounds_replay_history() {
    let mut c = Calls::new(
        Arc::new(TaskStore::new(1, 60000, 60000)),
        1,
        1,
        Duration::from_secs(45),
    )
    .unwrap();
    let o = call().owner().clone();
    let a = c.start(o.clone(), "a", [1; 32]).unwrap();
    c.end(&o, &a).unwrap();
    assert!(matches!(
        c.start(o.clone(), "a", [1; 32]),
        Err(Error::Conflict)
    ));
    let b = c.start(o.clone(), "b", [1; 32]).unwrap();
    c.end(&o, &a).unwrap();
    assert!(c.access(&o, &b).is_ok());
    c.end(&o, &b).unwrap();
    assert_eq!(c.end(&o, &a), Err(Error::NotFound));
    assert!(c.end(&o, &b).is_ok());
}
#[test]
fn one_user_leaves_calls_free_for_others() {
    let mut c = Calls::new(
        Arc::new(TaskStore::new(1, 60000, 60000)),
        3,
        2,
        Duration::from_secs(45),
    )
    .unwrap();
    let mut o = call().owner().clone();
    let mut open = Vec::new();
    for chat in ["a", "b"] {
        o.chat = chat.into();
        open.push((o.clone(), c.start(o.clone(), chat, [1; 32]).unwrap()));
    }
    o.chat = "c".into();
    assert!(matches!(
        c.start(o.clone(), "c", [1; 32]),
        Err(Error::UserLimit)
    ));
    let mut other = o.clone();
    other.principal = "other".into();
    other.chat = "d".into();
    assert!(c.start(other, "c", [1; 32]).is_ok());
    c.end(&open[0].0, &open[0].1).unwrap();
    assert!(c.start(o, "c", [1; 32]).is_ok());
}
#[test]
fn a_reloaded_client_takes_over_its_own_call_and_nobody_elses() {
    let tasks = Arc::new(TaskStore::new(1, 60000, 60000));
    let mut c = Calls::new(tasks, 2, 1, Duration::from_secs(45)).unwrap();
    let o = call().owner().clone();
    let old = c.start(o.clone(), "a", [1; 32]).unwrap();
    let Ok(Packet::Transcribe(turn, _)) = c.access(&o, &old).unwrap().input(1, 1, &[1, 0], true)
    else {
        panic!()
    };
    let refused = c.start(o.clone(), "b", [1; 32]).err();
    assert_eq!(refused, Some(Error::ChatHasCall { own: true }));
    let mut other = o.clone();
    other.principal = "other".into();
    let refused = c.start_or_replace(other, "b", [1; 32], true).err();
    assert_eq!(refused, Some(Error::ChatHasCall { own: false }));
    assert!(c.access(&o, &old).is_ok() && !turn.cancelled());
    // The user is at the limit of one call: the replaced call gives its place
    let new = c.start_or_replace(o.clone(), "b", [1; 32], true).unwrap();
    assert!(turn.cancelled() && c.access(&o, &old).is_err());
    assert!(c.access(&o, &new).is_ok());
    // A repeated request is the same call, not another take-over
    assert!(c.start_or_replace(o, "b", [1; 32], true).unwrap() == new);
}
#[test]
fn new_limits_apply_to_the_next_start() {
    let tasks = Arc::new(TaskStore::new(1, 60000, 60000));
    let mut c = Calls::new(tasks, 1, 1, Duration::from_secs(45)).unwrap();
    let mut o = call().owner().clone();
    let first = c.start(o.clone(), "a", [1; 32]).unwrap();
    let before = o.clone();
    o.chat = "second".into();
    assert_eq!(c.start(o.clone(), "b", [1; 32]).err(), Some(Error::UserLimit));
    c.set_limits(2, 2, Duration::from_secs(45));
    assert!(c.start(o, "b", [1; 32]).is_ok());
    c.set_limits(1, 1, Duration::from_secs(45));
    assert!(c.access(&before, &first).is_ok());
}
#[test]
fn an_open_call_keeps_the_lease_time_it_was_opened_with() {
    let tasks = Arc::new(TaskStore::new(1, 60000, 60000));
    let mut c = Calls::new(tasks, 2, 2, Duration::from_secs(120)).unwrap();
    let mut o = call().owner().clone();
    let long = c.start(o.clone(), "a", [1; 32]).unwrap();
    c.set_limits(2, 2, Duration::from_secs(40));
    o.chat = "second".into();
    let short = c.start(o, "b", [1; 32]).unwrap();
    c.reap(Instant::now() + Duration::from_secs(60));
    assert_eq!((c.contains(&long.call), c.contains(&short.call)), (true, false));
    c.reap(Instant::now() + Duration::from_secs(121));
    assert!(!c.contains(&long.call));
}
