//! The caller resolves the authenticated owner and current chat membership on every access.
use super::{
    call::Call,
    session::{Owner, State},
};
use cluaiz_cep::TaskStore;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;
#[derive(Clone, PartialEq, Eq)]
pub struct Lease {
    pub call: Uuid,
    pub client: Uuid,
}
#[derive(Debug, PartialEq)]
pub enum Error {
    NotFound,
    Conflict,
    Busy,
    /// This chat has a call: the same user's (`own`, which may be taken over), or another member's
    ChatHasCall { own: bool },
    /// The user already has as many open calls as one user may have
    UserLimit,
    Invalid,
}
struct Entry {
    call: Call,
    client: Uuid,
    key: String,
    digest: [u8; 32],
    seen: Instant,
    /// How long this call waits for its client, as set when it was opened
    timeout: Duration,
}
struct Closed {
    owner: Owner,
    key: String,
    lease: Lease,
    at: Instant,
}
pub struct Calls {
    closed: VecDeque<Closed>,
    tasks: Arc<TaskStore>,
    calls: HashMap<Uuid, Entry>,
    capacity: usize,
    per_user: usize,
    timeout: Duration,
}
impl Calls {
    /// `per_user` keeps a share of `capacity` free for other users.
    pub fn new(
        tasks: Arc<TaskStore>,
        capacity: usize,
        per_user: usize,
        timeout: Duration,
    ) -> Result<Self, Error> {
        if capacity == 0 || per_user == 0 || timeout.is_zero() {
            return Err(Error::Invalid);
        }
        Ok(Self {
            tasks,
            calls: HashMap::new(),
            closed: VecDeque::new(),
            capacity,
            per_user,
            timeout,
        })
    }
    /// New limits for the calls started from now on; open calls keep running, with the lease time
    /// they were opened with.
    pub fn set_limits(&mut self, capacity: usize, per_user: usize, timeout: Duration) {
        self.capacity = capacity.max(1);
        self.per_user = per_user.max(1);
        self.timeout = timeout.max(Duration::from_secs(1));
    }
    /// Run from the host timer as well as before admission, including while no clients are connected.
    pub fn reap(&mut self, now: Instant) {
        self.closed
            .retain(|c| now.saturating_duration_since(c.at) < self.timeout);
        self.calls.retain(|&id, entry| {
            if entry.call.session().state() == State::Ended {
                while self.closed.len() >= self.capacity {
                    self.closed.pop_front();
                }
                self.closed.push_back(Closed {
                    owner: entry.call.session().owner().clone(),
                    key: std::mem::take(&mut entry.key),
                    lease: Lease {
                        call: id,
                        client: entry.client,
                    },
                    at: now,
                });
                return false;
            }
            let keep = now.saturating_duration_since(entry.seen) < entry.timeout;
            if !keep {
                entry.call.end();
            }
            keep
        });
    }
    pub fn contains(&self, id: &Uuid) -> bool {
        self.calls.contains_key(id)
    }
    pub fn start(&mut self, owner: Owner, key: &str, digest: [u8; 32]) -> Result<Lease, Error> {
        self.start_or_replace(owner, key, digest, false)
    }
    /// With `take_over`, the user's own open call on this chat ends and the new one takes its place:
    /// a client that was reloaded has lost its lease and cannot end the old call itself.
    pub fn start_or_replace(
        &mut self,
        owner: Owner,
        key: &str,
        digest: [u8; 32],
        take_over: bool,
    ) -> Result<Lease, Error> {
        if key.trim().is_empty()
            || key.len() > 128
            || owner.principal.is_empty()
            || owner.chat.is_empty()
            || owner.organization.is_empty()
        {
            return Err(Error::Invalid);
        }
        let now = Instant::now();
        self.reap(now);
        if self
            .closed
            .iter()
            .any(|c| c.owner.principal == owner.principal && c.key == key)
        {
            return Err(Error::Conflict);
        }
        let mut replaced = None;
        for (&id, e) in &self.calls {
            let s = e.call.session();
            if owner.principal == s.owner().principal && key == e.key {
                if s.owner() != &owner
                    || digest != e.digest
                    || matches!(s.state(), State::Ended | State::Failed)
                {
                    return Err(Error::Conflict);
                }
                return Ok(Lease {
                    call: id,
                    client: e.client,
                });
            }
            if s.owner().chat == owner.chat
                && s.owner().organization == owner.organization
                && s.state() != State::Ended
            {
                let own = s.owner().principal == owner.principal;
                if !(own && take_over) {
                    return Err(Error::ChatHasCall { own });
                }
                replaced = Some(id);
            }
        }
        let freed = usize::from(replaced.is_some());
        let open = self
            .calls
            .values()
            .filter(|e| e.call.session().owner().principal == owner.principal)
            .count();
        if open - freed >= self.per_user {
            return Err(Error::UserLimit);
        }
        if self.calls.len() - freed >= self.capacity {
            return Err(Error::Busy);
        }
        if let Some(old) = replaced.and_then(|id| self.calls.get_mut(&id)) {
            old.call.end();
            self.reap(now);
        }
        let lease = Lease {
            call: Uuid::new_v4(),
            client: Uuid::new_v4(),
        };
        self.calls.insert(
            lease.call,
            Entry {
                call: Call::new(owner, self.tasks.clone()),
                client: lease.client,
                key: key.into(),
                digest,
                seen: now,
                timeout: self.timeout,
            },
        );
        Ok(lease)
    }
    fn entry(&mut self, owner: &Owner, lease: &Lease) -> Result<&mut Entry, Error> {
        self.reap(Instant::now());
        self.calls
            .get_mut(&lease.call)
            .filter(|e| e.client == lease.client && e.call.session().owner() == owner)
            .ok_or(Error::NotFound)
    }
    pub fn worker(&mut self, owner: &Owner, lease: &Lease) -> Result<&mut Call, Error> {
        Ok(&mut self.entry(owner, lease)?.call)
    }
    pub fn access(&mut self, owner: &Owner, lease: &Lease) -> Result<&mut Call, Error> {
        let e = self.entry(owner, lease)?;
        if matches!(e.call.session().state(), State::Ended | State::Failed) {
            return Err(Error::NotFound);
        }
        e.seen = Instant::now();
        Ok(&mut e.call)
    }
    pub fn end(&mut self, owner: &Owner, lease: &Lease) -> Result<(), Error> {
        self.reap(Instant::now());
        if self
            .closed
            .iter()
            .any(|c| &c.owner == owner && &c.lease == lease)
        {
            return Ok(());
        }
        self.entry(owner, lease)?.call.end();
        self.reap(Instant::now());
        Ok(())
    }
}
