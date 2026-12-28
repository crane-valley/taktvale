//! Administrative consensus is independent of gameplay votes and publisher storage.
mod client;
mod node;
mod store;
#[cfg(test)]
mod tests;

use super::super::super::super::checksum;
use super::super::{Edit, Member};
use super::{
    Answer, Caller, Client, Enrollment, Feed, Manifest, POLL, Position, Publisher, RESPONSE,
    Result, TIMEOUT, connect, connections, digest, invalid, periodic, query_all, validate_routes,
};
use rustls::pki_types::UnixTime;
use serde::{Deserialize, Serialize};
use std::path::Path;
use store::{Head, Store};

pub(super) use client::Reader;
pub use client::{administer_trust, checkpoint_authority, inspect_authority};
pub use node::serve_manager;

// 32 KiB policy, up to 259 pairs of request and resulting digests, a
// pending public issue and the framing fields. No private keys or world data.
const LIMIT_RPC: usize = 128 << 10;
const LIMIT_EDIT: usize = 8 << 10;

pub(super) fn enroll(dir: &Path, distribution: &Feed, seed: &Manifest) -> Result<String> {
    let feed = Feed::provision(
        dir,
        &seed.cluster,
        &seed.anchor,
        seed.revision,
        seed.position()?.digest,
        2,
        Enrollment::Managers(&distribution.id()),
    )?;
    for i in 1..=3 {
        Store::enroll(&dir.join(format!("state-{i}")), &feed, i, seed)?;
    }
    Ok(feed.id())
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    parent: Position,
    edit: Edit,
}

impl Change {
    fn id(&self) -> String {
        checksum(b"taktvale-management-request-v1\0", self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ballot {
    round: u64,
    manager: usize,
}

impl Ballot {
    fn valid(self) -> bool {
        self.round != 0 && (1..=3).contains(&self.manager)
    }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Vote {
    ballot: Ballot,
    change: Change,
    checked_at: u64,
}

impl Vote {
    fn fresh(ballot: Ballot, change: Change) -> Self {
        Self {
            ballot,
            change,
            checked_at: UnixTime::now().as_secs(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Message<T> {
    management: String,
    request: T,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum PeerRequest {
    Observe(Position),
    Prepare(Position, Ballot),
    Accept(Box<Vote>),
    Learn(Box<Head>),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    at: Position,
    promise: Option<Ballot>,
    pending: Option<Ballot>,
    newer: Option<Box<Head>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum PeerReply {
    Observed(Observation),
    Promised(Option<Box<Vote>>),
    Accepted,
    Learned(Position),
    Unavailable,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Request {
    Read(Option<Position>),
    Checkpoint,
    Decide(Box<Change>),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Outcome {
    Confirmed {
        decision: Position,
        current: Position,
        learned_by: Vec<usize>,
        repeated: bool,
    },
    Conflict,
    Invalid,
    Unavailable,
}
