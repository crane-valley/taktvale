//! The approval names one exact parent. All routes carry the same edit,
//! even when a reply is lost after a majority has stored the decision.
use super::super::agreement;
use super::*;
use serde_json::{Value, json};
use std::{
    num::NonZeroU32,
    time::{Duration, Instant},
};

pub(in super::super) struct Reader {
    client: Client,
    ports: [u16; 3],
    known: Option<(Manifest, Position)>,
    slots: Vec<usize>,
    preferred: Option<usize>,
    switches: u64,
}

impl Reader {
    fn new(client: Client, ports: [u16; 3]) -> Self {
        Self {
            client,
            ports,
            known: None,
            slots: Vec::new(),
            preferred: None,
            switches: 0,
        }
    }

    pub fn open(dir: &Path, ports: [u16; 3], distribution: &Feed, number: usize) -> Result<Self> {
        let client = Client::open(dir)?;
        if !distribution.managed()
            || client.caller != Caller::Reader(number)
            || client.feed.distribution() != Some(distribution.id().as_str())
        {
            return Err(invalid("wrong_management_reader"));
        }
        Ok(Self::new(client, ports))
    }

    fn query(&self, i: usize, end: Instant, request: &Request) -> Result<Answer> {
        let mut channel = connect(&self.client, self.ports[i], i, end)?;
        let request = Message {
            management: self.client.feed.id(),
            request,
        };
        channel.request(&request, POLL, end)?;
        channel.read(RESPONSE)
    }

    pub fn refresh(&mut self) -> Result<()> {
        self.poll(Request::Read(self.known.as_ref().map(|(_, p)| p.clone())))
    }

    fn poll(&mut self, request: Request) -> Result<()> {
        self.slots.clear();
        let replies = query_all(|i, end| self.query(i, end, &request).ok());
        let (answer, slots, selected) =
            agreement(replies, self.preferred).ok_or_else(|| invalid("no_management_quorum"))?;
        match answer {
            Answer::Current(at) if self.known.as_ref().is_some_and(|(_, p)| *p == at) => {}
            Answer::Snapshot(raw) if raw.len() <= super::super::LIMIT as usize => {
                let next = Manifest::parse(raw.as_bytes())?;
                next.check_source(&self.client.feed)?;
                if let Some((prior, _)) = &self.known {
                    prior.check_next(&next)?;
                }
                let at = next.position()?;
                self.known = Some((next, at));
            }
            _ => return Err(invalid("manager_read_refused")),
        }
        if self.preferred.is_some_and(|n| n != selected) {
            self.switches += 1;
        }
        self.preferred = Some(selected);
        self.slots = slots;
        Ok(())
    }

    pub fn current(&self) -> Option<(&Manifest, &Position)> {
        self.known.as_ref().map(|(m, p)| (m, p))
    }

    pub fn status(&self) -> Value {
        json!({"management":self.client.feed.id(),"ports":self.ports,
            "quorum":self.slots.len()>=2,"agreed_by":self.slots,
            "last_manager":self.preferred,"switches":self.switches})
    }
}

fn operator(identity: &Path, ports: [u16; 3]) -> Result<(Client, usize)> {
    validate_routes(&ports, 2000)?;
    let client = Client::open(identity)?;
    let Caller::Operator(number) = client.caller else {
        return Err(invalid("expected_trust_operator"));
    };
    Ok((client, number))
}

/// Inspect a policy only when two management identities return the same snapshot.
pub fn inspect_authority(identity: &Path, ports: [u16; 3]) -> Result<Value> {
    let (client, _) = operator(identity, ports)?;
    let mut reader = Reader::new(client, ports);
    reader.refresh()?;
    let mut report = reader
        .current()
        .ok_or_else(|| invalid("no_management_quorum"))?
        .0
        .describe()?;
    report["authority"] = reader.status();
    Ok(report)
}

/// Write only the agreed public policy into a new enrollment directory.
/// Freeze administrative changes and fence the old group before cutover.
pub fn checkpoint_authority(
    identity: &Path,
    ports: [u16; 3],
    revision: u32,
    expected: &str,
    dir: &Path,
) -> Result<Value> {
    let (client, _) = operator(identity, ports)?;
    let mut reader = Reader::new(client, ports);
    reader.poll(Request::Checkpoint)?;
    let (policy, at) = reader
        .current()
        .ok_or_else(|| invalid("no_management_quorum"))?;
    if at.revision != revision || at.digest != expected {
        return Err(invalid("stale_trust_revision"));
    }
    let mut report = policy.publish(&crate::publication::Files::acquire(dir, true)?)?;
    report["authority"] = reader.status();
    Ok(report)
}

fn send(client: &Client, ports: [u16; 3], i: usize, change: &Change) -> Result<Outcome> {
    let end = Instant::now() + TIMEOUT;
    let mut channel = connect(client, ports[i], i, end)?;
    let msg = Message {
        management: client.feed.id(),
        request: Request::Decide(Box::new(change.clone())),
    };
    // The manager can need a survey, two voting rounds and publication.
    channel.request(&msg, LIMIT_EDIT, Instant::now() + Duration::from_secs(8))?;
    channel.read(LIMIT_EDIT)
}

/// Submit one approved voter change. Retry the identical command on another
/// manager after a broken connection, a preemption or an inconclusive reply.
pub fn administer_trust(
    identity: &Path,
    ports: [u16; 3],
    revision: u32,
    parent: &str,
    member: &str,
    install: Option<(NonZeroU32, &Path)>,
) -> Result<Value> {
    if !digest(parent) {
        return Err(invalid("invalid_trust_digest"));
    }
    let (client, number) = operator(identity, ports)?;
    let change = Change {
        parent: Position {
            revision,
            digest: parent.to_owned(),
        },
        edit: Edit::read(Member::parse(member)?, install)?,
    };
    let mut attempted = Vec::new();
    for offset in 0..3 {
        let i = (number - 1 + offset) % 3;
        attempted.push(i + 1);
        match send(&client, ports, i, &change) {
            Ok(Outcome::Confirmed {
                decision,
                current,
                learned_by,
                repeated,
            }) => {
                if decision.revision.checked_sub(1) != Some(revision)
                    || current.revision < decision.revision
                    || !digest(&decision.digest)
                    || !digest(&current.digest)
                    || !learned_by.contains(&(i + 1))
                    || learned_by.len() < 2
                    || learned_by.iter().any(|n| !(1..=3).contains(n))
                    || !learned_by.windows(2).all(|p| p[0] < p[1])
                {
                    return Err(invalid("wrong_trust_receipt"));
                }
                return Ok(
                    json!({"version":1,"management":client.feed.id(),"manager":i+1,
                    "operator":number,"attempted":attempted,"request":change.id(),
                    "repeated":repeated,"revision":decision.revision,"digest":decision.digest,
                    "current":current,"learned_by":learned_by}),
                );
            }
            Ok(Outcome::Conflict) => return Err(invalid("stale_trust_revision")),
            Ok(Outcome::Invalid) => return Err(invalid("invalid_voter_change")),
            Ok(Outcome::Unavailable) | Err(_) => {}
        }
    }
    Err(invalid("trust_decision_unconfirmed"))
}
