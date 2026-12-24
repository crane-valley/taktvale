//! An operator selects public voter identities in one directory. Independent
//! authenticated hosts pull snapshots without giving a game key write access.
mod mirror;
use super::super::super::{digest, network::connections};
use super::super::{
    Result,
    tls::distribution::{Feed, Publisher, Subscriber, TIMEOUT},
};
use super::{Epoch, FILE, LIMIT, Manifest, invalid};
use crate::{party::address, publication};
pub(super) use mirror::{Binding, require_confirmation};
use mirror::{MAX_AGE_MS, Mirror, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    thread,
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

#[derive(Deserialize, Serialize)]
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
    let trust = read_source(&publication::directory(source)?.join(FILE))?;
    let at = trust.position()?;
    let feed = Feed::provision(
        dir,
        &trust.cluster,
        &trust.anchor,
        at.revision,
        at.digest.clone(),
        count,
    )?;
    for host in 1..=count {
        mirror::enroll(&dir.join(format!("mirror-{host}")), &trust, &feed, host)?;
    }
    Ok(
        json!({"version":1,"feed":feed.id(),"cluster":feed.cluster,"anchor":feed.anchor,
        "revision":at.revision,"digest":at.digest,"hosts":count,"valid_days":90}),
    )
}

struct Source {
    file: PathBuf,
    trust: Manifest,
    position: Position,
    reports: Vec<Option<Instant>>,
}

impl Source {
    fn open(dir: &Path, feed: &Feed) -> Result<Self> {
        let file = publication::directory(dir)?.join(FILE);
        let trust = read_source(&file)?;
        trust.check_source(feed)?;
        let position = trust.position()?;
        Ok(Self {
            file,
            trust,
            position,
            reports: vec![None; feed.hosts.len()],
        })
    }

    fn refresh(&mut self) -> Result<()> {
        // Refusing a poll invalidates the follower's confirmation. Even
        // restoring the same bytes requires a new report from that host.
        self.reload().inspect_err(|_| self.reports.fill(None))
    }

    fn reload(&mut self) -> Result<()> {
        let trust = read_source(&self.file)?;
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

    fn status(&mut self, feed: &str, port: u16) -> Value {
        let available = self.refresh().is_ok();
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
        json!({"role":"publisher","transport":"mtls-1.3","feed":feed,"port":port,
            "available":available,"revision":self.position.revision,"digest":self.position.digest,
            "hosts":self.reports.len(),"reported_current":reported})
    }
}

fn control(
    mut input: impl BufRead,
    mut output: impl Write,
    status: impl Fn() -> Result<Value>,
) -> Result<Value> {
    let ready = json!({"version":1,"op":"ready","ok":true,"local":status()?});
    writeln!(output, "{ready}")?;
    output.flush()?;
    loop {
        let mut line = Vec::new();
        if input.by_ref().take(4097).read_until(b'\n', &mut line)? == 0 {
            return Ok(json!({"version":1,"local":status()?}));
        }
        if line.len() > 4096 {
            return Err(invalid("command_limit"));
        }
        let reply = if serde_json::from_slice::<Value>(&line).ok() == Some(json!({"op":"status"})) {
            json!({"version":1,"op":"status","ok":true,"local":status()?})
        } else {
            json!({"version":1,"ok":false,"message":"invalid_command"})
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
}

/// Publish public trust snapshots on an independent, read-only loopback route.
pub fn publish_trust(
    dir: &Path,
    port: u16,
    identity: &Path,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    let publisher = Publisher::open(identity)?;
    let feed = publisher.feed.id();
    let source = Mutex::new(Source::open(dir, &publisher.feed)?);
    let local = || source.lock().map_err(|_| invalid("restart_publisher"));
    let listener = TcpListener::bind(address(port))?;
    let port = listener.local_addr()?.port();
    connections(
        listener,
        |tcp| {
            let (host, mut channel) = publisher.accept(tcp)?;
            let poll: Poll = channel.read(POLL)?;
            if poll.feed != feed {
                return Err(invalid("wrong_trust_feed"));
            }
            let answer = local()?.serve(host, poll).unwrap_or(Answer::Refused);
            channel.reply(&answer, RESPONSE)
        },
        || control(input, output, || Ok(local()?.status(&feed, port))),
    )
}

struct Follower {
    client: Subscriber,
    mirror: Mirror,
    port: u16,
    poll_ms: u64,
    polls: u64,
    updates: u64,
    failures: u64,
}

impl Follower {
    fn fetch(&self) -> Result<Answer> {
        let end = Instant::now() + TIMEOUT;
        let tcp = TcpStream::connect_timeout(&address(self.port).into(), TIMEOUT)?;
        let mut channel = self.client.connect(tcp, end)?;
        let request = Poll {
            feed: self.client.feed.id(),
            at: self.mirror.position.clone(),
            confirmed: self.mirror.fresh(),
        };
        channel.request(&request, POLL, end)?;
        channel.read(RESPONSE)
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
        let Ok(observed) = now() else {
            self.failures += 1;
            return "clock_error";
        };
        // The short grace period covers an unreachable endpoint. An
        // authenticated conflict invalidates the confirmation immediately.
        let Ok(answer) = self.fetch() else {
            self.failures += 1;
            return "unreachable";
        };
        if self.install(answer, observed).is_err() {
            self.failures += 1;
            if self.mirror.invalidate().is_err() {
                return "storage_error";
            }
            return "rejected";
        }
        "current"
    }

    fn status(&self, state: &str) -> Value {
        json!({"role":"follower","transport":"mtls-1.3","port":self.port,
            "feed":self.client.feed.id(),"host":self.client.host,"state":state,
            "revision":self.mirror.position.revision,"digest":self.mirror.position.digest,
            "poll_ms":self.poll_ms,"max_age_ms":MAX_AGE_MS,"polls":self.polls,
            "updates":self.updates,"failures":self.failures})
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
    if port == 0 || !(250..=5000).contains(&poll_ms) {
        return Err(invalid("invalid_distribution_route"));
    }
    let client = Subscriber::open(identity)?;
    let mirror = Mirror::open(dir, &client.feed, client.host)?;
    let file = publication::directory(dir)?.join(FILE);
    let binding = mirror.binding.clone();
    let mut follower = Follower {
        client,
        mirror,
        port,
        poll_ms,
        polls: 0,
        updates: 0,
        failures: 0,
    };
    let status = Mutex::new(follower.status("starting"));
    let (stop, wait) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let shared = &status;
        scope.spawn(move || {
            loop {
                let state = follower.poll();
                let Ok(mut current) = shared.lock() else {
                    break;
                };
                *current = follower.status(state);
                drop(current);
                if !matches!(
                    wait.recv_timeout(Duration::from_millis(poll_ms)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        });
        let result = control(input, output, || {
            let mut report = status
                .lock()
                .map_err(|_| invalid("restart_follower"))?
                .clone();
            let fresh = Epoch::read(file.clone()).is_ok_and(|epoch| {
                epoch.trust.mirror.as_ref() == Some(&binding) && report["digest"] == epoch.digest
            });
            report["fresh"] = fresh.into();
            Ok(report)
        });
        drop(stop);
        result
    })
}
