//! Only a committed policy can leave this store on a reader connection.
//! One atomic file carries the current decision and the next slot's promises.
use super::{
    Ballot, Change, Feed, LIMIT_RPC, Manifest, Position, Result, Vote, checksum, digest, invalid,
};
use crate::publication::Files;
use rustls::pki_types::UnixTime;
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};

const FILE: &str = "manager.json";
// Each replacement retires a new fingerprint and can enable one more
// withdrawal. Three original voters can each be withdrawn once as well.
const MAX_EDITS: usize = 2 * super::super::super::MAX_KEYS + 3;

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    request: String,
    digest: String,
    installation: Option<(super::Member, u64)>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Head {
    pub policy: Manifest,
    receipts: Vec<Decision>,
}

impl Head {
    pub fn at(&self) -> Result<Position> {
        self.policy.position()
    }

    fn check(&self, feed: &Feed) -> Result<()> {
        Manifest::parse(&self.policy.encode()?)?;
        self.policy.check_source(feed)?;
        if self.receipts.len() > MAX_EDITS
            || self.receipts.len() != (self.policy.revision - feed.revision) as usize
            || self
                .receipts
                .iter()
                .any(|r| !digest(&r.request) || !digest(&r.digest))
            || self.receipts.last().map_or(&feed.digest, |r| &r.digest) != &self.at()?.digest
        {
            return Err(invalid("invalid_management_history"));
        }
        Ok(())
    }

    pub fn recorded(&self, change: &Change) -> Option<Position> {
        let first = self.policy.revision - self.receipts.len() as u32;
        let parent = change.parent.revision;
        if parent < first || parent >= self.policy.revision {
            return None;
        }
        let receipt = &self.receipts[(parent - first) as usize];
        (receipt.request == change.id()).then(|| Position {
            revision: parent + 1,
            digest: receipt.digest.clone(),
        })
    }

    pub fn advance(&self, change: &Change) -> Result<Self> {
        self.advance_at(change, UnixTime::now())
    }

    // A restart may happen after a chosen replacement expired. Recheck the
    // certificate at the original manager's validation time for replay only.
    pub fn replay(&self, vote: &Vote) -> Result<Self> {
        self.advance_at(
            &vote.change,
            UnixTime::since_unix_epoch(Duration::from_secs(vote.checked_at)),
        )
    }

    fn advance_at(&self, change: &Change, now: UnixTime) -> Result<Self> {
        if change.parent != self.at()? {
            return Err(invalid("stale_trust_revision"));
        }
        if self.receipts.len() >= MAX_EDITS {
            return Err(invalid("trust_limit"));
        }
        let policy = change.edit.apply(&self.policy, now)?;
        let mut receipts = self.receipts.clone();
        receipts.push(Decision {
            request: change.id(),
            digest: policy.position()?.digest,
            installation: change
                .edit
                .install
                .as_ref()
                .map(|_| (change.edit.member, now.as_secs())),
        });
        Ok(Self { policy, receipts })
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    pub head: Head,
    pub promise: Option<Ballot>,
    pub accepted: Option<Vote>,
}

impl State {
    fn learned(head: Head) -> Self {
        Self {
            head,
            promise: None,
            accepted: None,
        }
    }

    fn check(&self, feed: &Feed) -> Result<()> {
        self.head.check(feed)?;
        if self.promise.is_some_and(|p| !p.valid()) {
            return Err(invalid("invalid_manager_ballot"));
        }
        if let Some(vote) = &self.accepted {
            if !vote.ballot.valid() || Some(vote.ballot) > self.promise {
                return Err(invalid("invalid_manager_vote"));
            }
            self.head.replay(vote)?;
        }
        Ok(())
    }

    fn encode(&self, id: &str, number: usize) -> Result<Vec<u8>> {
        let seal = checksum(b"taktvale-manager-store-v1\0", (id, number, self));
        let raw = serde_json::to_vec(&(id, number, self, seal))?;
        if raw.len() > LIMIT_RPC {
            return Err(invalid("manager_limit"));
        }
        Ok(raw)
    }
}

pub(super) struct Store {
    files: Files,
    id: String,
    number: usize,
    state: State,
    data: Vec<u8>,
    failed: bool,
}

impl Store {
    pub fn enroll(dir: &Path, feed: &Feed, number: usize, policy: &Manifest) -> Result<()> {
        let head = Head {
            policy: policy.clone(),
            receipts: vec![],
        };
        head.check(feed)?;
        Files::acquire(dir, true)?.publish(FILE, &State::learned(head).encode(&feed.id(), number)?)
    }

    pub fn open(dir: &Path, feed: &Feed, number: usize) -> Result<Self> {
        let files = Files::acquire(dir, false)?;
        let data = files.read(FILE, LIMIT_RPC as u64)?;
        let (_, _, state, _): (String, usize, State, String) = serde_json::from_slice(&data)?;
        let id = feed.id();
        state.check(feed)?;
        if state.encode(&id, number)? != data {
            return Err(invalid("wrong_manager_store"));
        }
        Ok(Self {
            files,
            id,
            number,
            state,
            data,
            failed: false,
        })
    }

    pub fn read(&self) -> Result<&State> {
        if self.failed || self.files.read(FILE, LIMIT_RPC as u64)? != self.data {
            return Err(invalid("restart_manager"));
        }
        Ok(&self.state)
    }

    fn save(&mut self, state: State) -> Result<()> {
        let data = state.encode(&self.id, self.number)?;
        // Publication can fail after the rename. Reopen before making
        // another promise, serving a snapshot or acknowledging any vote.
        self.failed = true;
        self.files.publish(FILE, &data)?;
        self.state = state;
        self.data = data;
        self.failed = false;
        Ok(())
    }

    pub fn prepare(&mut self, parent: &Position, ballot: Ballot) -> Result<Option<Vote>> {
        let mut state = self.read()?.clone();
        if !ballot.valid() || state.head.at()? != *parent || state.promise >= Some(ballot) {
            return Err(invalid("manager_preempted"));
        }
        state.promise = Some(ballot);
        let prior = state.accepted.clone();
        self.save(state)?;
        Ok(prior)
    }

    pub fn accept(&mut self, vote: Vote) -> Result<()> {
        let mut state = self.read()?.clone();
        if state.promise != Some(vote.ballot) {
            return Err(invalid("manager_preempted"));
        }
        if let Some(old) = &state.accepted
            && old.ballot == vote.ballot
        {
            return if *old == vote {
                Ok(())
            } else {
                Err(invalid("conflicting_manager_vote"))
            };
        }
        state.head.replay(&vote)?;
        state.accepted = Some(vote);
        self.save(state)
    }

    pub fn learn(&mut self, head: Head, feed: &Feed) -> Result<Position> {
        let current = &self.read()?.head;
        head.check(feed)?;
        let position = head.at()?;
        if !head.receipts.starts_with(&current.receipts) {
            return Err(invalid("conflicting_management_history"));
        }
        if position == current.at()? {
            return Ok(position);
        }
        current.policy.check_next_at(&head.policy, |member| {
            head.receipts[current.receipts.len()..]
                .iter()
                .rev()
                .filter_map(|r| r.installation)
                .find(|(id, _)| *id == member)
                .map(|(_, at)| UnixTime::since_unix_epoch(Duration::from_secs(at)))
                .ok_or_else(|| invalid("missing_installation_time"))
        })?;
        self.save(State::learned(head))?;
        Ok(position)
    }
}
