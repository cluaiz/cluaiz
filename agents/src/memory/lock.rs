//! The lock of a user: one PIN or pattern, and the things it stands before: a chat, a project, an organisation,
//! the App. `<CLUAIZ_HOME>/config/locks.json` keeps the hashes (Argon2id) and what is locked; which things are open
//! now is only in memory, so a start of the Engine locks everything again.
//!
//! A locked chat or project is closed to everybody except the user who locked it, and to them too until the PIN was
//! given. An organisation is locked for one user: the others go on working in it. [`directory::access`] and
//! `Project::role` ask here, so the API, the AI tools and the automations get the same answer.

use super::{directory::{self, Org}, SessionHeader};
use crate::workspace::projects::{Project, Projects};
use anyhow::{Context, Result};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant, SystemTime};

/// Wrong tries before the first wait
const FREE_TRIES: u32 = 5;
/// Seconds to wait after each further wrong try; the last one for all that follow
const WAITS: [i64; 5] = [30, 60, 300, 900, 3600];
/// Minutes without use until an open thing is locked again, when the user chose nothing else
pub const OPEN_MINUTES: u32 = 15;
pub const MAX_OPEN_MINUTES: u32 = 24 * 60;
/// How long the file is not looked at again: only a restored backup changes it from outside
const LOOK: Duration = Duration::from_secs(1);
/// No 0, O, 1, I or L: the code is written on paper
const LETTERS: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// 4 to 12 digits
    Pin,
    /// At least 4 of the 9 dots, each once, as their numbers: `14789`
    Pattern,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Secret {
    kind: Kind,
    hash: String,
    /// The hash of the recovery code
    recovery: String,
    #[serde(default)]
    wrong: u32,
    /// Unix seconds before which no try is looked at
    #[serde(default)]
    wait_until: i64,
    /// The App asks for it at its start
    #[serde(default)]
    app: bool,
    #[serde(default = "open_minutes")]
    open_minutes: u32,
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    later: cluaiz_core::Later,
}

fn open_minutes() -> u32 { OPEN_MINUTES }

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Locked {
    by: String,
    /// RFC 3339, UTC
    at: String,
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    later: cluaiz_core::Later,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    users: BTreeMap<String, Secret>,
    /// By the key of [`Thing::key`]
    #[serde(default)]
    things: BTreeMap<String, Locked>,
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    later: cluaiz_core::Later,
}

/// What can be locked
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Thing {
    Chat(String),
    Project(String),
    Org(String),
}

impl Thing {
    /// `chat:<id>`, `project:<id>` or `org:<id>`, as a caller writes it
    pub fn parse(text: &str) -> Option<Self> {
        let (kind, id) = text.split_once(':')?;
        let id = Some(id).filter(|id| !id.is_empty() && !id.contains(char::is_whitespace))?.to_string();
        match kind {
            "chat" => Some(Self::Chat(id)),
            "project" => Some(Self::Project(id)),
            "org" => Some(Self::Org(id)),
            _ => None,
        }
    }

    /// An organisation is locked for one user, so the user is in its key
    fn key(&self, user: &str) -> String {
        match self {
            Self::Org(_) => format!("{self}@{user}"),
            _ => self.to_string(),
        }
    }
}

impl std::fmt::Display for Thing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Chat(id) => write!(f, "chat:{id}"),
            Self::Project(id) => write!(f, "project:{id}"),
            Self::Org(id) => write!(f, "org:{id}"),
        }
    }
}

/// The lock that stands before a thing now
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    /// What is locked: the thing itself, or the project or organisation it is in
    pub thing: Thing,
    pub by: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error("There is no PIN yet: make one with `lock.set_up`")]
    NoPin,
    #[error("There is a PIN already: change it with `lock.change`")]
    HasPin,
    #[error("A PIN is 4 to 12 digits; a pattern is 4 to 9 different dots, as their numbers 1 to 9")]
    BadPin,
    #[error("Wrong. {left} more tries before a wait")]
    Wrong { left: u32 },
    #[error("Too many wrong tries: wait {seconds} seconds")]
    Wait { seconds: i64 },
    #[error("Only its owner locks it")]
    NotYours,
    #[error("This is not locked by you")]
    NotLocked,
    #[error("There is no such thing for you: `chat:<id>`, `project:<id>` or `org:<id>`")]
    NoThing,
    #[error("Personal is locked with the lock of the App")]
    Personal,
    #[error(transparent)]
    Store(#[from] anyhow::Error),
}

struct Cached { path: PathBuf, looked: Instant, time: Option<SystemTime>, book: Arc<Book> }

static CACHE: RwLock<Option<Cached>> = RwLock::new(None);
/// One change or try at a time, so that tries made at once all count
static CHANGE: Mutex<()> = Mutex::new(());
/// Until when a user has a key open
static OPEN: LazyLock<Mutex<HashMap<(String, String), Instant>>> = LazyLock::new(Mutex::default);

/// The file, which no file method and no confined command reads or writes
pub fn path() -> PathBuf {
    cluaiz_core::EnvironmentManager::current().global_dir.join("config").join("locks.json")
}

fn open_now() -> MutexGuard<'static, HashMap<(String, String), Instant>> {
    OPEN.lock().unwrap_or_else(|error| error.into_inner())
}

fn read(path: &PathBuf) -> Result<Book> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).with_context(|| format!("{} cannot be read", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Book::default()),
        Err(error) => Err(error.into()),
    }
}

/// The book, or why it cannot be read
fn book() -> Result<Arc<Book>> {
    let path = path();
    let known = |fresh: bool| CACHE.read().unwrap_or_else(|error| error.into_inner()).as_ref()
        .filter(|cached| cached.path == path && (!fresh || cached.looked.elapsed() < LOOK)).map(|cached| (cached.time, cached.book.clone()));
    if let Some((_, book)) = known(true) { return Ok(book); }
    let time = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok();
    let book = match known(false) {
        Some((before, book)) if before == time => book,
        _ => Arc::new(read(&path)?),
    };
    *CACHE.write().unwrap_or_else(|error| error.into_inner()) = Some(Cached { path, looked: Instant::now(), time, book: book.clone() });
    Ok(book)
}

/// For a question whether something is locked. While the file cannot be read what was known before counts
fn known() -> Arc<Book> {
    book().unwrap_or_else(|error| {
        tracing::warn!("The locks cannot be read: {error:#}");
        CACHE.read().unwrap_or_else(|error| error.into_inner()).as_ref().map(|cached| cached.book.clone()).unwrap_or_default()
    })
}

/// Changes the book in one step; an error of `change` still keeps what it counted
fn changed<T>(change: impl FnOnce(&mut Book) -> Result<T, Refused>) -> Result<T, Refused> {
    let _one = CHANGE.lock().unwrap_or_else(|error| error.into_inner());
    let path = path();
    let mut book = read(&path)?;
    let done = change(&mut book);
    let body = serde_json::to_vec_pretty(&book).map_err(anyhow::Error::from)?;
    std::fs::create_dir_all(path.parent().context("folder").map_err(Refused::Store)?).map_err(anyhow::Error::from)?;
    super::write_whole(&path, &body).map_err(anyhow::Error::from)?;
    let time = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok();
    *CACHE.write().unwrap_or_else(|error| error.into_inner()) = Some(Cached { path, looked: Instant::now(), time, book: Arc::new(book) });
    done
}

fn hashed(secret: &str) -> Result<String, Refused> {
    let salt = SaltString::encode_b64(uuid::Uuid::new_v4().as_bytes()).map_err(|error| anyhow::anyhow!("salt: {error}"))?;
    Ok(argon2::Argon2::default().hash_password(secret.as_bytes(), &salt).map_err(|error| anyhow::anyhow!("hash: {error}"))?.to_string())
}

fn fits(hash: &str, secret: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|hash| argon2::Argon2::default().verify_password(secret.as_bytes(), &hash).is_ok())
}

/// `ABCD-EFGH-JKMN-PQRS`, about 79 bits
fn new_code() -> String {
    let bytes = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()].map(|id| id.as_u128());
    // The low 56 bits of such an id are random: eight letters of 7 bits
    let letters: Vec<u8> = bytes.iter().flat_map(|number| (0..8).map(move |at| {
        let part = (number >> (at * 7)) as usize % 128;
        LETTERS[part % LETTERS.len()]
    })).collect();
    letters.chunks(4).map(|part| String::from_utf8_lossy(part).into_owned()).collect::<Vec<_>>().join("-")
}

fn plain_code(code: &str) -> String {
    code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

fn check_form(kind: Kind, secret: &str) -> Result<(), Refused> {
    let digits = secret.bytes().all(|b| b.is_ascii_digit());
    let fits = match kind {
        Kind::Pin => (4..=12).contains(&secret.len()) && digits,
        Kind::Pattern => (4..=9).contains(&secret.len()) && digits && !secret.contains('0') && (1..secret.len()).all(|at| !secret[..at].contains(&secret[at..=at])),
    };
    if fits { Ok(()) } else { Err(Refused::BadPin) }
}

/// What opens: the PIN or pattern, or the recovery code
pub enum Proof<'a> {
    Pin(&'a str),
    Recovery(&'a str),
}

/// Looks at one try and counts it
fn prove<'a>(book: &'a mut Book, user: &str, proof: &Proof) -> Result<&'a mut Secret, Refused> {
    let now = chrono::Utc::now().timestamp();
    let secret = book.users.get_mut(user).ok_or(Refused::NoPin)?;
    if secret.wait_until > now { return Err(Refused::Wait { seconds: secret.wait_until - now }); }
    let right = match proof {
        Proof::Pin(text) => fits(&secret.hash, text),
        Proof::Recovery(code) => fits(&secret.recovery, &plain_code(code)),
    };
    if right {
        (secret.wrong, secret.wait_until) = (0, 0);
        return Ok(secret);
    }
    secret.wrong = secret.wrong.saturating_add(1);
    if secret.wrong < FREE_TRIES { return Err(Refused::Wrong { left: FREE_TRIES - secret.wrong }); }
    let seconds = WAITS[((secret.wrong - FREE_TRIES) as usize).min(WAITS.len() - 1)];
    secret.wait_until = now + seconds;
    Err(Refused::Wait { seconds })
}

/// What a user has set up
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// None: no PIN yet
    pub kind: Option<Kind>,
    pub app: bool,
    pub open_minutes: u32,
    /// Seconds until the next try is looked at
    pub wait_seconds: i64,
    pub things: Vec<LockedThing>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LockedThing {
    pub thing: String,
    pub since: String,
    pub open: bool,
}

pub fn status(user: &str) -> Result<Status> {
    let book = book()?;
    let things = book.things.iter().filter(|(_, lock)| lock.by == user)
        .map(|(key, lock)| LockedThing { thing: key.split('@').next().unwrap_or(key).into(), since: lock.at.clone(), open: is_open(user, key) }).collect();
    Ok(match book.users.get(user) {
        None => Status { kind: None, app: false, open_minutes: OPEN_MINUTES, wait_seconds: 0, things: Vec::new() },
        Some(one) => Status { kind: Some(one.kind), app: one.app, open_minutes: one.open_minutes, wait_seconds: (one.wait_until - chrono::Utc::now().timestamp()).max(0), things },
    })
}

/// The first PIN of a user; the recovery code, which is shown once
pub fn set_up(user: &str, kind: Kind, secret: &str) -> Result<String, Refused> {
    check_form(kind, secret)?;
    let (code, hash) = (new_code(), hashed(secret)?);
    let recovery = hashed(&plain_code(&code))?;
    changed(|book| {
        if book.users.contains_key(user) { return Err(Refused::HasPin); }
        // Locks without a PIN count for nothing, and do not come back with a new one
        book.things.retain(|_, lock| lock.by != user);
        book.users.insert(user.into(), Secret { kind, hash, recovery, wrong: 0, wait_until: 0, app: false, open_minutes: OPEN_MINUTES, later: Default::default() });
        Ok(())
    })?;
    Ok(code)
}

/// A new PIN for the same locks. After the recovery code there is a new code too
pub fn change(user: &str, proof: Proof, kind: Kind, secret: &str) -> Result<Option<String>, Refused> {
    check_form(kind, secret)?;
    let hash = hashed(secret)?;
    let code = matches!(proof, Proof::Recovery(_)).then(new_code);
    let recovery = code.as_ref().map(|code| hashed(&plain_code(code))).transpose()?;
    changed(|book| {
        let one = prove(book, user, &proof)?;
        (one.kind, one.hash) = (kind, hash);
        if let Some(recovery) = recovery { one.recovery = recovery; }
        Ok(())
    })?;
    Ok(code)
}

/// The lock of the App, and after how many minutes without use a thing is locked again
pub fn settings(user: &str, secret: &str, app: Option<bool>, minutes: Option<u32>) -> Result<(), Refused> {
    changed(|book| {
        let one = prove(book, user, &Proof::Pin(secret))?;
        if let Some(app) = app { one.app = app; }
        if let Some(minutes) = minutes { one.open_minutes = minutes.clamp(1, MAX_OPEN_MINUTES); }
        Ok(())
    })
}

/// Whether the PIN is right (the locked App asks)
pub fn check(user: &str, secret: &str) -> Result<(), Refused> {
    changed(|book| prove(book, user, &Proof::Pin(secret)).map(|_| ()))
}

/// Ends the PIN and every lock of the user
pub fn turn_off(user: &str, secret: &str) -> Result<(), Refused> {
    changed(|book| {
        prove(book, user, &Proof::Pin(secret))?;
        book.users.remove(user);
        book.things.retain(|_, lock| lock.by != user);
        Ok(())
    })?;
    close(user, None);
    Ok(())
}

/// Whether the thing is there and the user's to lock: a chat or project of their own, or an organisation they are in
fn check_own(user: &str, thing: &Thing) -> Result<(), Refused> {
    match thing {
        Thing::Chat(id) => {
            let header = super::store_for(id).header(id)?.ok_or(Refused::NoThing)?;
            if directory::access(&header, user).is_none() { return Err(Refused::NoThing); }
            if directory::owner_of(&header) != user || matches!(header.kind.as_deref(), Some("automation" | "run")) { return Err(Refused::NotYours); }
        }
        Thing::Project(id) => {
            let found = Projects::shared().get(id)?.filter(|found| found.project.kind != crate::workspace::homes::KIND).ok_or(Refused::NoThing)?;
            if found.project.role(user)?.is_none() { return Err(Refused::NoThing); }
            if found.project.owner() != user { return Err(Refused::NotYours); }
        }
        Thing::Org(id) if directory::is_personal_org(id) => return Err(Refused::Personal),
        Thing::Org(id) => if !directory::in_org(id, user)? { return Err(Refused::NoThing) },
    }
    Ok(())
}

/// Locks a thing at once. Locked already by the user: nothing changes but that it is closed
pub fn add(user: &str, thing: &Thing) -> Result<(), Refused> {
    let key = thing.key(user);
    if !book()?.things.get(&key).is_some_and(|lock| lock.by == user) {
        check_own(user, thing)?;
        changed(|book| {
            if !book.users.contains_key(user) { return Err(Refused::NoPin); }
            let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            book.things.insert(key, Locked { by: user.into(), at, later: Default::default() });
            Ok(())
        })?;
    }
    close(user, Some(thing));
    Ok(())
}

/// Takes the lock off for good
pub fn remove(user: &str, thing: &Thing, secret: &str) -> Result<(), Refused> {
    let key = thing.key(user);
    changed(|book| {
        prove(book, user, &Proof::Pin(secret))?;
        if !book.things.get(&key).is_some_and(|lock| lock.by == user) { return Err(Refused::NotLocked); }
        book.things.remove(&key);
        Ok(())
    })?;
    close(user, Some(thing));
    Ok(())
}

/// Opens a locked thing for the user until it was not used for their `open_minutes`, which are returned
pub fn open(user: &str, thing: &Thing, secret: &str) -> Result<u32, Refused> {
    let key = thing.key(user);
    let minutes = changed(|book| {
        let minutes = prove(book, user, &Proof::Pin(secret))?.open_minutes;
        if !book.things.get(&key).is_some_and(|lock| lock.by == user) { return Err(Refused::NotLocked); }
        Ok(minutes)
    })?;
    open_now().insert((user.into(), key), Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
    Ok(minutes)
}

/// Locks an open thing again, or all of them
pub fn close(user: &str, thing: Option<&Thing>) {
    let key = thing.map(|thing| thing.key(user));
    open_now().retain(|(who, what), _| who != user || key.as_ref().is_some_and(|key| key != what));
}

fn is_open(user: &str, key: &str) -> bool {
    open_now().get(&(user.to_string(), key.to_string())).is_some_and(|until| *until > Instant::now())
}

/// The first of these things that is closed to `user`
fn bar(user: &str, things: &[Thing]) -> Option<Bar> {
    let book = known();
    if book.things.is_empty() { return None; }
    things.iter().find_map(|thing| {
        let key = thing.key(user);
        // A lock of a user without a PIN could be opened by nobody
        let lock = book.things.get(&key).filter(|lock| book.users.contains_key(&lock.by))?;
        (lock.by != user || !is_open(user, &key)).then(|| Bar { thing: thing.clone(), by: lock.by.clone() })
    })
}

/// What a use of these things keeps open for the user
fn keep(user: &str, things: &[Thing]) {
    let book = known();
    let Some(one) = book.users.get(user).filter(|_| !book.things.is_empty()) else { return };
    let (now, mut open) = (Instant::now(), open_now());
    for thing in things {
        if let Some(until) = open.get_mut(&(user.to_string(), thing.key(user))).filter(|until| **until > now) {
            *until = now + Duration::from_secs(u64::from(one.open_minutes) * 60);
        }
    }
}

/// Nobody has locked anything: the questions below need no look at a chat or project then
pub fn none() -> bool { known().things.is_empty() }

fn of_chat(header: &SessionHeader) -> Vec<Thing> {
    let chat = header.id.split("/agents/").next().unwrap_or(&header.id);
    let project = header.project_id.iter().map(|id| Thing::Project(id.clone()));
    std::iter::once(Thing::Chat(chat.into())).chain(project).chain([Thing::Org(directory::org_of(header))]).collect()
}

/// The lock that closes a chat to `user` now: its own, its project's or its organisation's. An agent of a chat is part
/// of the chat
pub fn of(header: &SessionHeader, user: &str) -> Option<Bar> {
    if none() { None } else { bar(user, &of_chat(header)) }
}

/// The lock that closes a project to `user` now: its own or its organisation's
pub fn of_project(project: &Project, user: &str) -> Option<Bar> {
    if none() { None } else { bar(user, &[Thing::Project(project.id.clone()), Thing::Org(project.org())]) }
}

/// The lock that closes an organisation to `user` now
pub fn of_org(org: &str, user: &str) -> Option<Bar> {
    if none() { None } else { bar(user, &[Thing::Org(org.into())]) }
}

/// The lock of the organisation's owner: while it is on nobody else renames or deletes it
pub fn kept_by_owner(org: &Org, user: &str) -> Option<Bar> {
    let book = known();
    let thing = Thing::Org(org.id.clone());
    let locked = org.owner != user && book.users.contains_key(&org.owner) && book.things.contains_key(&thing.key(&org.owner));
    locked.then(|| Bar { thing, by: org.owner.clone() })
}

/// The lock that closes something made in these chats, in this project and organisation
pub fn of_item<'a>(user: &str, chats: impl Iterator<Item = &'a str>, project: Option<&str>, org: &str) -> Option<Bar> {
    if none() { return None; }
    let things: Vec<Thing> = chats.map(|id| Thing::Chat(id.into())).chain(project.map(|id| Thing::Project(id.into()))).chain([Thing::Org(org.into())]).collect();
    bar(user, &things)
}

/// A use of the chat by `user`: it stays open
pub fn used(header: &SessionHeader, user: &str) {
    if !none() { keep(user, &of_chat(header)); }
}

pub fn used_project(project: &Project, user: &str) {
    if !none() { keep(user, &[Thing::Project(project.id.clone()), Thing::Org(project.org())]); }
}

pub fn used_org(org: &str, user: &str) {
    if !none() { keep(user, &[Thing::Org(org.into())]); }
}

/// Whether a chat has a lock, also while it is open, that `from` does not stand behind too: what is searched from
/// there leaves it out, so that nothing of it is copied to where no lock is
pub fn apart(header: &SessionHeader, from: Option<&SessionHeader>) -> bool {
    let book = known();
    if book.things.is_empty() { return false; }
    let same = from.map(of_chat).unwrap_or_default();
    of_chat(header).iter().filter(|thing| !same.contains(thing))
        .any(|thing| book.things.get(&thing.key(directory::owner_of(header))).is_some_and(|lock| book.users.contains_key(&lock.by)))
}

/// The folders of everything that is closed to `user` now, for the file methods, the attachments and the confined
/// commands. `None`: closed to somebody, for a command that runs for nobody in particular
pub fn folders(user: Option<&str>) -> Vec<PathBuf> {
    let book = known();
    let mut folders = vec![path()];
    for (key, lock) in book.things.iter().filter(|(_, lock)| book.users.contains_key(&lock.by)) {
        if is_open(&lock.by, key) && user.is_none_or(|user| user == lock.by) { continue; }
        match Thing::parse(key.split('@').next().unwrap_or(key)) {
            Some(Thing::Chat(id)) => folders.push(cluaiz_core::EnvironmentManager::current().session_dir(&id)),
            Some(Thing::Project(id)) => match Projects::shared().get(&id) {
                Ok(found) => folders.extend(found.into_iter().flat_map(|found| [found.folder, found.work_dir])),
                Err(error) => tracing::warn!("The folder of a locked project cannot be read: {error:#}"),
            },
            // The others in it go on working
            Some(Thing::Org(id)) if user.is_none_or(|user| user == lock.by) => folders.extend(directory::org_home(&id)),
            _ => {}
        }
    }
    folders
}

/// What is gone is not locked: a later thing may get the same name
pub fn forget(thing: &Thing) {
    let of = |key: &str| key.split('@').next() == Some(&thing.to_string());
    if !known().things.keys().any(|key| of(key)) { return; }
    if let Err(error) = changed(|book| { book.things.retain(|key, _| !of(key)); Ok(()) }) { tracing::warn!("The lock of {thing} was not removed: {error}"); }
}

/// `user` left the organisation: what they locked there is the lock of its owner now, so that it does not stay
/// closed for good. An owner without a PIN could not open it, so then the lock goes. What only the user could open
/// before stays theirs
pub fn hand_over(org: &Org, user: &str) -> Result<()> {
    let mine: Vec<Thing> = book()?.things.iter().filter(|(_, lock)| lock.by == user).filter_map(|(key, _)| Thing::parse(key.split('@').next()?)).collect();
    let (mut given, mut gone) = (Vec::new(), Vec::new());
    for thing in mine {
        match &thing {
            Thing::Org(id) => if *id == org.id { gone.push(thing.key(user)) },
            Thing::Project(id) => if Projects::shared().get(id)?.is_some_and(|found| found.project.org() == org.id) { given.push(thing.key(user)) },
            Thing::Chat(id) => if let Some(header) = super::store_for(id).header(id)? {
                if directory::org_of(&header) == org.id && directory::access_behind_lock(&header, &org.owner).is_some() { given.push(thing.key(user)); }
            },
        }
    }
    if given.is_empty() && gone.is_empty() { return Ok(()); }
    changed(|book| {
        let has_pin = book.users.contains_key(&org.owner);
        for key in &given {
            if has_pin { if let Some(lock) = book.things.get_mut(key) { lock.by = org.owner.clone(); } } else { book.things.remove(key); }
        }
        gone.iter().for_each(|key| { book.things.remove(key); });
        Ok(())
    }).map_err(anyhow::Error::from)
}

#[cfg(test)]
#[path = "test_lock.rs"]
mod tests;
