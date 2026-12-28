//! Public trust from one local directory or a replicated administrative group.
mod authority;
mod freshness;
mod mirror;
mod replicas;
mod service;
use super::super::super::{digest, network::connections};
use super::super::{
    Result,
    tls::distribution::{Caller, Client, Enrollment, Feed, Publisher, TIMEOUT},
};
use super::{CONFIRMATION_MS as MAX_AGE_MS, Epoch, FILE, LIMIT, Manifest, invalid};
use crate::{party::address, publication};
pub use authority::{administer_trust, checkpoint_authority, inspect_authority, serve_manager};
use freshness::{Age, Timed};
pub(super) use mirror::{Binding, require_confirmation};
use mirror::{Mirror, now};
use replicas::{Receipt, Replica};
pub use replicas::{bridge_trust, replicate_trust};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use service::{connect, control, periodic, query_all, validate_routes};
use std::{
    io::{BufRead, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

const POLL: usize = 512;
const RESPONSE: usize = 2 * LIMIT as usize + 512;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Position {
    revision: u32,
    digest: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Poll {
    feed: String,
    at: Position,
    confirmed: bool,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Answer {
    Current(Position),
    Snapshot(String),
    Refused,
}

fn read_source(path: &Path) -> Result<Manifest> {
    let trust = Manifest::parse(&publication::read(path, LIMIT)?)?;
    if trust.mirror.is_some() {
        return Err(invalid("expected_trust_source"));
    }
    Ok(trust)
}

/// Bootstrap independent distribution credentials and unconfirmed host mirrors.
pub fn provision_distribution(dir: &Path, source: &Path, count: usize) -> Result<Value> {
    provision(dir, source, count, Enrollment::Single)
}

/// Enroll three publishers and two forwarding credentials for one operator.
pub fn provision_redundant_distribution(dir: &Path, source: &Path, count: usize) -> Result<Value> {
    provision(dir, source, count, Enrollment::Redundant)
}

/// Bootstrap independent management and distribution groups from one seed.
pub fn provision_managed_distribution(dir: &Path, source: &Path, count: usize) -> Result<Value> {
    provision(dir, source, count, Enrollment::Managed)
}

fn provision(dir: &Path, source: &Path, count: usize, group: Enrollment<'_>) -> Result<Value> {
    let trust = read_source(&publication::directory(source)?.join(FILE))?;
    let at = trust.position()?;
    let feed = Feed::provision(
        dir,
        &trust.cluster,
        &trust.anchor,
        at.revision,
        at.digest.clone(),
        count,
        group,
    )?;
    for host in 1..=count {
        mirror::enroll(&dir.join(format!("mirror-{host}")), &trust, &feed, host)?;
    }
    let mut result = json!({"version":1,"feed":feed.id(),"cluster":feed.cluster,"anchor":feed.anchor,
        "revision":at.revision,"digest":at.digest,"hosts":count,"valid_days":90});
    if feed.replicated() {
        for number in 1..=3 {
            Replica::enroll(
                &dir.join(format!("replica-{number}")),
                &feed,
                number,
                &trust,
            )?;
        }
        result["publishers"] = json!(3);
        result["required"] = json!(2);
        result["forwarders"] = json!(2);
    }
    if feed.managed() {
        let management = authority::enroll(&dir.join("management"), &feed, &trust)?;
        result["management"] = json!(management);
        result["managers"] = json!(3);
        result["operators"] = json!(2);
    }
    Ok(result)
}

enum Origin {
    Directory(PathBuf),
    Replica(Replica),
}

struct Source {
    origin: Origin,
    trust: Manifest,
    position: Position,
    reports: Vec<Option<Instant>>,
    observation: Option<Age>,
}

impl Source {
    fn open(dir: &Path, feed: &Feed) -> Result<Self> {
        let file = publication::directory(dir)?.join(FILE);
        let trust = read_source(&file)?;
        trust.check_source(feed)?;
        Self::new(Origin::Directory(file), trust, feed)
    }

    fn new(origin: Origin, trust: Manifest, feed: &Feed) -> Result<Self> {
        let position = trust.position()?;
        Ok(Self {
            origin,
            trust,
            position,
            reports: vec![None; feed.hosts.len()],
            observation: None,
        })
    }

    fn refresh(&mut self) -> Result<()> {
        // Refusing a poll invalidates the follower's confirmation. Even
        // restoring the same bytes requires a new report from that host.
        self.reload().inspect_err(|_| self.reports.fill(None))
    }

    fn reload(&mut self) -> Result<()> {
        let trust = match &self.origin {
            Origin::Directory(file) => read_source(file)?,
            Origin::Replica(replica) => return replica.verify(),
        };
        let position = trust.position()?;
        if self.position != position {
            self.trust.check_next(&trust)?;
            self.trust = trust;
            self.position = position;
            self.reports.fill(None);
        }
        Ok(())
    }

    fn serve(&mut self, host: usize, request: Poll) -> Result<Answer> {
        self.refresh()?;
        let report = &mut self.reports[host - 1];
        if request.at == self.position {
            *report = request.confirmed.then(Instant::now);
            return Ok(Answer::Current(self.position.clone()));
        }
        *report = None;
        if request.at.revision >= self.position.revision || !digest(&request.at.digest) {
            return Ok(Answer::Refused);
        }
        let snapshot =
            String::from_utf8(self.trust.encode()?).map_err(|_| invalid("invalid_voter_trust"))?;
        Ok(Answer::Snapshot(snapshot))
    }

    fn authority_age(&mut self) -> Result<u64> {
        self.observation
            .ok_or_else(|| invalid("no_management_confirmation"))
            .and_then(Age::ms)
            .inspect_err(|_| {
                self.observation = None;
                self.reports.fill(None);
            })
    }

    fn status(&mut self, feed: &Feed, port: u16) -> Value {
        let managed = feed.managed();
        let age = if managed {
            self.authority_age().ok()
        } else {
            None
        };
        let available = self.refresh().is_ok() && (!managed || age.is_some());
        let reported: Vec<_> = self
            .reports
            .iter()
            .enumerate()
            .filter_map(|(index, t)| {
                (available
                    && t.is_some_and(|last| last.elapsed() < Duration::from_millis(MAX_AGE_MS)))
                .then_some(index + 1)
            })
            .collect();
        let mut status = json!({"role":"publisher","transport":"mtls-1.3","feed":feed.id(),"port":port,
            "available":available,"revision":self.position.revision,"digest":self.position.digest,
            "hosts":self.reports.len(),"reported_current":reported});
        if managed {
            status["authority_fresh"] = json!(age.is_some());
            status["authority_age_ms"] = json!(age);
            status["max_age_ms"] = json!(MAX_AGE_MS);
        }
        if let Origin::Replica(replica) = &self.origin {
            status["publisher"] = json!(replica.number);
        }
        status
    }
}

/// Serve host polls on loopback. Only the separately pinned forwarders
/// can install snapshots in an enrolled replica.
pub fn publish_trust(
    dir: &Path,
    port: u16,
    identity: &Path,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    let publisher = Publisher::open(identity)?;
    if publisher.feed.distribution().is_some() {
        return Err(invalid("wrong_publisher"));
    }
    let feed = publisher.feed.id();
    let source = Mutex::new(if publisher.feed.replicated() {
        let (store, trust) = Replica::open(dir, &publisher.feed, publisher.number)?;
        Source::new(Origin::Replica(store), trust, &publisher.feed)?
    } else {
        Source::open(dir, &publisher.feed)?
    });
    let local = || source.lock().map_err(|_| invalid("restart_publisher"));
    let listener = TcpListener::bind(address(port))?;
    let port = listener.local_addr()?.port();
    connections(
        listener,
        |tcp| {
            let received = Age::start();
            let (caller, mut channel) = publisher.accept(tcp)?;
            match caller {
                Caller::Host(host) => {
                    let poll: Poll = channel.read(POLL)?;
                    if poll.feed != feed {
                        return Err(invalid("wrong_trust_feed"));
                    }
                    if publisher.feed.managed() {
                        let response = {
                            let mut source = local()?;
                            source.authority_age()?;
                            let value = source.serve(host, poll).unwrap_or(Answer::Refused);
                            Timed {
                                age_ms: source.authority_age()?,
                                value,
                            }
                        };
                        channel.reply(&response, RESPONSE)
                    } else {
                        let answer = local()?.serve(host, poll).unwrap_or(Answer::Refused);
                        channel.reply(&answer, RESPONSE)
                    }
                }
                Caller::Forwarder(_) => {
                    let result = if publisher.feed.managed() {
                        let update = channel.read(RESPONSE)?;
                        local()?.store_confirmation(received, update)
                    } else {
                        let update = channel.read(RESPONSE)?;
                        local()?.store_update(update)
                    };
                    let receipt = result.unwrap_or(Receipt::Refused);
                    channel.reply(&receipt, POLL)
                }
                _ => Err(invalid("wrong_distribution_role")),
            }
        },
        || control(input, output, || Ok(local()?.status(&publisher.feed, port))),
    )
}

struct Follower {
    client: Client,
    host: usize,
    mirror: Mirror,
    ports: Vec<u16>,
    poll_ms: u64,
    polls: u64,
    updates: u64,
    failures: u64,
    agreeing: Vec<usize>,
    selected: Option<usize>,
    switches: u64,
}

// Compare complete replies from this poll only. A failure is never a vote.
// Index i is authenticated against pin i before a response enters the array.
fn agreement(
    mut replies: [Option<Answer>; 3],
    preferred: Option<usize>,
) -> Option<(Answer, Vec<usize>, usize)> {
    for i in 0..2 {
        let Some(answer) = &replies[i] else { continue };
        let votes: Vec<_> = replies
            .iter()
            .enumerate()
            .filter(|(_, r)| r.as_ref() == Some(answer))
            .map(|(j, _)| j + 1)
            .collect();
        if votes.len() >= 2 {
            let chosen = preferred.filter(|v| votes.contains(v)).unwrap_or(votes[0]);
            return Some((replies[chosen - 1].take()?, votes, chosen));
        }
    }
    None
}

impl Follower {
    fn fetch(&self, request: &Poll, index: usize, end: Instant) -> Result<Timed<Answer>> {
        let mut channel = connect(&self.client, self.ports[index], index, end)?;
        channel.request(request, POLL, end)?;
        if self.client.feed.managed() {
            channel.read(RESPONSE)
        } else {
            Ok(Timed {
                age_ms: 0,
                value: channel.read(RESPONSE)?,
            })
        }
    }

    fn install(&mut self, answer: Answer, observed: u64) -> Result<()> {
        let snapshot = match answer {
            Answer::Current(position) if position == self.mirror.position => None,
            Answer::Snapshot(raw) if raw.len() <= LIMIT as usize => {
                let next = Manifest::parse(raw.as_bytes())?;
                next.check_source(&self.client.feed)?;
                Some(next)
            }
            _ => return Err(invalid("trust_refused")),
        };
        let changed = snapshot.is_some();
        self.mirror.apply(snapshot, observed)?;
        if changed {
            self.updates += 1;
        }
        Ok(())
    }

    fn poll(&mut self) -> &'static str {
        self.polls += 1;
        self.agreeing.clear();
        let Ok(observed) = now() else {
            self.failures += 1;
            return "clock_error";
        };
        let request = Poll {
            feed: self.client.feed.id(),
            at: self.mirror.position.clone(),
            confirmed: self.mirror.fresh(),
        };
        let (answer, votes, selected, age_ms) = if self.client.feed.replicated() {
            let responses = query_all(|index, end| self.fetch(&request, index, end).ok());
            let Some(vote) = freshness::majority(responses, self.selected) else {
                self.failures += 1;
                return "no_quorum";
            };
            vote
        } else {
            let Ok(answer) = self.fetch(&request, 0, Instant::now() + TIMEOUT) else {
                self.failures += 1;
                return "unreachable";
            };
            (answer.value, vec![1], 1, 0)
        };
        // The publisher sampled after this poll started. Deduct its
        // upstream age from our local start, never the arrival time.
        let Some(observed) = observed.checked_sub(age_ms) else {
            self.failures += 1;
            return "clock_error";
        };
        // A minority cannot extend the last confirmation. Two matching
        // refusals invalidate it immediately, as does a failed installation.
        if self.install(answer, observed).is_err() {
            self.failures += 1;
            if self.mirror.invalidate().is_err() {
                return "storage_error";
            }
            return "rejected";
        }
        if self.selected.is_some_and(|old| old != selected) {
            self.switches += 1;
        }
        self.selected = Some(selected);
        self.agreeing = votes;
        "current"
    }

    fn status(&self, state: &str) -> Value {
        let mut report = json!({"role":"follower","transport":"mtls-1.3",
            "feed":self.client.feed.id(),"host":self.host,"state":state,
            "revision":self.mirror.position.revision,"digest":self.mirror.position.digest,
            "poll_ms":self.poll_ms,"max_age_ms":MAX_AGE_MS,"polls":self.polls,
            "updates":self.updates,"failures":self.failures});
        if self.client.feed.replicated() {
            report["ports"] = json!(self.ports);
            report["agreed_by"] = json!(self.agreeing);
            report["last_publisher"] = json!(self.selected);
            report["switches"] = json!(self.switches);
        } else {
            report["port"] = json!(self.ports[0]);
        }
        report
    }
}

/// Keep a single host mirror current until the private supervisor closes.
pub fn follow_trust(
    dir: &Path,
    port: u16,
    identity: &Path,
    poll_ms: u64,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    follow(dir, vec![port], identity, poll_ms, input, output)
}

/// Require two independent confirmations from the same three-publisher poll.
pub fn follow_redundant_trust(
    dir: &Path,
    ports: [u16; 3],
    identity: &Path,
    poll_ms: u64,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    follow(dir, ports.to_vec(), identity, poll_ms, input, output)
}

fn follow(
    dir: &Path,
    ports: Vec<u16>,
    identity: &Path,
    poll_ms: u64,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    validate_routes(&ports, poll_ms)?;
    let client = Client::open(identity)?;
    let Caller::Host(host) = client.caller else {
        return Err(invalid("expected_trust_host"));
    };
    if client.feed.replicated() != (ports.len() == 3) {
        return Err(invalid("wrong_publisher_count"));
    }
    let mirror = Mirror::open(dir, &client.feed, host)?;
    let file = publication::directory(dir)?.join(FILE);
    let binding = mirror.binding.clone();
    let mut follower = Follower {
        client,
        host,
        mirror,
        ports,
        poll_ms,
        polls: 0,
        updates: 0,
        failures: 0,
        agreeing: vec![],
        selected: None,
        switches: 0,
    };
    periodic(
        input,
        output,
        poll_ms,
        follower.status("starting"),
        move || {
            let state = follower.poll();
            follower.status(state)
        },
        |report| {
            let fresh = Epoch::read(file.clone()).is_ok_and(|epoch| {
                epoch.trust.mirror.as_ref() == Some(&binding) && report["digest"] == epoch.digest
            });
            report["fresh"] = fresh.into();
        },
    )
}
