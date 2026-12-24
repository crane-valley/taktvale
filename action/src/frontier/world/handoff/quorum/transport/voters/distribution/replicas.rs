//! The operator replicates one sequence of public voter policies. A publisher
//! acknowledges a new position only after its own directory is durable.
use super::super::super::super::checksum;
use super::{
    Caller, Client, Feed, Manifest, POLL, Position, RESPONSE, Result, Source, connect, invalid,
    periodic, query_all, validate_routes,
};
use crate::publication::Files;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    path::Path,
    time::Instant,
};

#[cfg(test)]
mod tests;

const RECORD: &str = "replica.json";

pub(super) struct Replica {
    files: Files,
    feed: String,
    pub number: usize,
    data: Vec<u8>,
    failed: bool,
}

fn record(feed: &str, number: usize, trust: &Manifest) -> Result<Vec<u8>> {
    let snapshot =
        String::from_utf8(trust.encode()?).map_err(|_| invalid("invalid_voter_trust"))?;
    let seal = checksum(b"taktvale-trust-replica-v1\0", (feed, number, &snapshot));
    let data = serde_json::to_vec(&(feed, number, snapshot, seal))?;
    if data.len() > RESPONSE {
        return Err(invalid("trust_limit"));
    }
    Ok(data)
}

impl Replica {
    pub fn enroll(dir: &Path, feed: &Feed, number: usize, trust: &Manifest) -> Result<()> {
        Files::acquire(dir, true)?.publish(RECORD, &record(&feed.id(), number, trust)?)
    }

    pub fn open(dir: &Path, feed: &Feed, number: usize) -> Result<(Self, Manifest)> {
        let files = Files::acquire(dir, false)?;
        let data = files.read(RECORD, RESPONSE as u64)?;
        let (_, _, raw, _): (String, usize, String, String) = serde_json::from_slice(&data)?;
        let trust = Manifest::parse(raw.as_bytes())?;
        trust.check_source(feed)?;
        let feed = feed.id();
        if data != record(&feed, number, &trust)? {
            return Err(invalid("wrong_trust_replica"));
        }
        Ok((
            Self {
                files,
                feed,
                number,
                data,
                failed: false,
            },
            trust,
        ))
    }

    pub fn verify(&self) -> Result<()> {
        if self.failed || self.files.read(RECORD, RESPONSE as u64)? != self.data {
            return Err(invalid("restart_trust_replica"));
        }
        Ok(())
    }

    fn replace(&mut self, trust: &Manifest) -> Result<()> {
        let next = record(&self.feed, self.number, trust)?;
        // A failed directory sync can leave the new file visible. Do not
        // acknowledge either position again until the store is reopened.
        self.failed = true;
        self.files.publish(RECORD, &next)?;
        self.data = next;
        self.failed = false;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    feed: String,
    at: Position,
    snapshot: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub(super) enum Receipt {
    Stored(Position),
    Refused,
}

impl Source {
    pub(super) fn store_update(&mut self, update: Update) -> Result<Receipt> {
        self.refresh()?;
        let super::Origin::Replica(store) = &mut self.origin else {
            return Err(invalid("not_a_trust_replica"));
        };
        if update.feed != store.feed {
            return Err(invalid("wrong_trust_feed"));
        }
        if update.at != self.position {
            let raw = update
                .snapshot
                .ok_or_else(|| invalid("missing_trust_snapshot"))?;
            if raw.len() as u64 > super::LIMIT {
                return Err(invalid("trust_limit"));
            }
            let next = Manifest::parse(raw.as_bytes())?;
            if next.position()? != update.at {
                return Err(invalid("wrong_trust_position"));
            }
            self.trust.check_next(&next)?;
            self.reports.fill(None);
            store.replace(&next)?;
            self.trust = next;
            self.position = update.at;
        } else if let Some(raw) = update.snapshot
            && raw.as_bytes() != self.trust.encode()?
        {
            return Err(invalid("wrong_trust_position"));
        }
        Ok(Receipt::Stored(self.position.clone()))
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Delivery {
    Idle,
    Stored,
    Refused,
    #[default]
    Failed,
}

struct Forwarder {
    client: Client,
    number: usize,
    source: Source,
    ports: [u16; 3],
    deliveries: [Delivery; 3],
    polls: u64,
}

impl Forwarder {
    fn send(&self, index: usize, end: Instant) -> Result<Delivery> {
        let mut channel = connect(&self.client, self.ports[index], index, end)?;
        let snapshot = if self.deliveries[index] == Delivery::Stored {
            None
        } else {
            Some(
                String::from_utf8(self.source.trust.encode()?)
                    .map_err(|_| invalid("invalid_voter_trust"))?,
            )
        };
        let update = Update {
            feed: self.client.feed.id(),
            at: self.source.position.clone(),
            snapshot,
        };
        channel.request(&update, RESPONSE, end)?;
        Ok(match channel.read(POLL)? {
            Receipt::Stored(at) if at == self.source.position => Delivery::Stored,
            Receipt::Stored(_) => Delivery::Failed,
            Receipt::Refused => Delivery::Refused,
        })
    }

    fn poll(&mut self) -> &'static str {
        self.polls += 1;
        let previous = self.source.position.clone();
        if self.source.refresh().is_err() {
            self.deliveries.fill(Delivery::Idle);
            return "source_error";
        }
        if previous != self.source.position {
            self.deliveries.fill(Delivery::Idle);
        }
        self.deliveries = query_all(|index, end| self.send(index, end).unwrap_or_default());
        match self
            .deliveries
            .iter()
            .filter(|d| **d == Delivery::Stored)
            .count()
        {
            3 => "current",
            2 => "degraded",
            _ => "no_quorum",
        }
    }

    fn status(&self, state: &str) -> Value {
        let slots = |kind| {
            self.deliveries
                .iter()
                .enumerate()
                .filter_map(|(i, d)| (*d == kind).then_some(i + 1))
                .collect::<Vec<_>>()
        };
        let confirmed = slots(Delivery::Stored);
        json!({"role":"forwarder","transport":"mtls-1.3","feed":self.client.feed.id(),
            "forwarder":self.number,"ports":self.ports,"state":state,"polls":self.polls,
            "revision":self.source.position.revision,"digest":self.source.position.digest,
            "quorum":confirmed.len() >= 2,"stored_by":confirmed,
            "refused_by":slots(Delivery::Refused),"failed_routes":slots(Delivery::Failed)})
    }
}

/// Transfer an operator's public trust decisions to three independently pinned stores.
pub fn replicate_trust(
    dir: &Path,
    ports: [u16; 3],
    identity: &Path,
    poll_ms: u64,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    validate_routes(&ports, poll_ms)?;
    let client = Client::open(identity)?;
    let Caller::Forwarder(number) = client.caller else {
        return Err(invalid("expected_trust_forwarder"));
    };
    let source = Source::open(dir, &client.feed)?;
    let mut worker = Forwarder {
        client,
        number,
        source,
        ports,
        deliveries: [Delivery::Idle; 3],
        polls: 0,
    };
    periodic(
        input,
        output,
        poll_ms,
        worker.status("starting"),
        move || {
            let state = worker.poll();
            worker.status(state)
        },
        |_| {},
    )
}
