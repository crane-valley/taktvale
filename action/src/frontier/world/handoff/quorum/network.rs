//! One length-delimited request per connection on loopback routes.
//! No voter lock is held across a peer call.
use super::{
    MAX_SLOTS, Member, Result, checksum, invalid,
    monitor::{Pulse, Watch},
    replica::{Ballot, Chosen, Replica, Round, Vote},
    transport::{Endpoint, Transport},
};
use crate::party::address;
use serde::{Deserialize, Serialize};
use std::{
    io::ErrorKind,
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) const PAGE: usize = 32;
const WORKERS: usize = 4;
const PROBE: Duration = Duration::from_millis(200);
pub(super) const CONNECT: Duration = Duration::from_millis(750);
pub(super) const RPC: Duration = Duration::from_secs(20);
const REQUEST: usize = 2048;
const RESPONSE: usize = 4 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Message<T> {
    cluster: String,
    build: String,
    from: Member,
    to: Member,
    body: T,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Query {
    Probe,
    Fetch {
        slots: usize,
        head: String,
        through: Option<usize>,
    },
    Refresh,
    Check(String),
    Poll(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Action {
    Prepare {
        parent: String,
        ballot: Ballot,
        takeover: bool,
    },
    Accept(Vote),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Reply {
    Pulse(Pulse),
    Suffix {
        through: usize,
        entries: Vec<Chosen>,
    },
    Current,
    Intent(Action),
    Round(Round),
    Accepted,
    Refused,
}

pub(super) struct Network {
    pub me: Member,
    pub transport: Transport,
    ports: [u16; 3],
    cluster: String,
    replica: Mutex<Replica>,
    // Serialize all local rounds without blocking peer listeners or holding voter state.
    pub coordinator: Mutex<()>,
    pub watch: Option<Mutex<Watch>>,
    pub peer_wait: Duration,
    intent: Mutex<Option<(Member, String, Action)>>,
}

struct Shutdown<'a>(&'a AtomicBool, SocketAddr);

impl Drop for Shutdown<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        // Also wake acceptors if the supervisor unwinds. No idle polling.
        for _ in 0..WORKERS {
            let _ = TcpStream::connect_timeout(&self.1, CONNECT);
        }
    }
}

impl Network {
    #[cfg(test)]
    pub fn new(me: Member, ports: [u16; 3], replica: Replica) -> Result<Self> {
        Self::open(me, ports, replica, None)
    }

    #[cfg(test)]
    pub fn open(
        me: Member,
        ports: [u16; 3],
        replica: Replica,
        identity: Option<&Path>,
    ) -> Result<Self> {
        Self::configured(me, ports, replica, identity, None)
    }

    pub fn configured(
        me: Member,
        ports: [u16; 3],
        mut replica: Replica,
        identity: Option<&Path>,
        voters: Option<&Path>,
    ) -> Result<Self> {
        if ports.contains(&0) || (0..3).any(|n| ports[..n].contains(&ports[n])) {
            return Err(invalid("invalid_routes"));
        }
        let transport = match identity {
            None if voters.is_some() => return Err(invalid("region_tls_required")),
            None => Transport::Loopback,
            Some(dir) => Transport::configured(dir, &replica.cluster, Some(me), voters)?,
        };
        replica.require_profile(identity.is_some(), transport.players(), voters.is_some())?;
        Ok(Self {
            me,
            transport,
            ports,
            cluster: replica.cluster.clone(),
            replica: Mutex::new(replica),
            coordinator: Mutex::new(()),
            watch: None,
            peer_wait: RPC,
            intent: Mutex::new(None),
        })
    }

    pub fn local(&self) -> Result<MutexGuard<'_, Replica>> {
        let replica = self.replica.lock().map_err(|_| invalid("restart_voter"))?;
        replica.healthy()?;
        Ok(replica)
    }

    fn message<T>(&self, to: Member, body: T) -> Message<T> {
        Message {
            cluster: self.cluster.clone(),
            build: env!("ACTION_SOURCE").into(),
            from: self.me,
            to,
            body,
        }
    }

    fn matches<T>(&self, msg: &Message<T>) -> bool {
        msg.cluster == self.cluster
            && msg.build == env!("ACTION_SOURCE")
            && msg.to == self.me
            && msg.from != self.me
    }

    fn call(&self, peer: Member, query: Query) -> Result<Reply> {
        let addr = address(self.ports[peer as usize]);
        let probe = matches!(query, Query::Probe);
        let (connect, limit, wait) = if probe {
            (PROBE, REQUEST, PROBE)
        } else {
            (CONNECT, RESPONSE, self.peer_wait)
        };
        let tcp = TcpStream::connect_timeout(&addr.into(), connect)?;
        let end = Instant::now() + wait;
        let mut stream = self
            .transport
            .connect(tcp, peer, end.min(Instant::now() + connect))?;
        stream.request(&self.message(peer, query), REQUEST, end)?;
        let msg: Message<Reply> = stream.read(limit)?;
        if !self.matches(&msg) || msg.from != peer {
            return Err(invalid("wrong_peer"));
        }
        Ok(msg.body)
    }

    pub fn probe(&self, peer: Member) -> Option<Pulse> {
        match self.call(peer, Query::Probe) {
            Ok(Reply::Pulse(pulse)) if pulse.valid() => Some(pulse),
            _ => None,
        }
    }

    // A supervisor sync targets the prefix seen on its first fetch.
    // Never chase a live writer or hold a voter lock across network IO.
    pub fn pull(&self, peer: Member) -> Result<()> {
        let mut goal = None;
        while let Some(through) = self.pull_page(peer, goal)? {
            goal = Some(through);
        }
        Ok(())
    }

    pub(super) fn pull_page(&self, peer: Member, goal: Option<usize>) -> Result<Option<usize>> {
        let (slots, head) = {
            let replica = self.local()?;
            (replica.len(), replica.active.head.clone())
        };
        if goal.is_some_and(|end| end <= slots) {
            return Ok(None);
        }
        let query = Query::Fetch {
            slots,
            head,
            through: goal,
        };
        let Reply::Suffix { through, entries } = self.call(peer, query)? else {
            return Err(invalid("unavailable_prefix"));
        };
        if !(slots..=MAX_SLOTS).contains(&through)
            || goal.is_some_and(|end| end != through)
            || entries.len() != PAGE.min(through - slots)
        {
            return Err(invalid("invalid_suffix_page"));
        }
        let mut replica = self.local()?;
        if replica.len() != slots {
            return Err(invalid("stale_head"));
        }
        replica.learn(&entries)?;
        Ok((replica.len() < through).then_some(through))
    }

    pub fn refresh(&self, peer: Member) -> Result<()> {
        if !matches!(self.call(peer, Query::Refresh)?, Reply::Current) {
            return Err(invalid("unavailable_peer"));
        }
        Ok(())
    }

    // A poll on the listener carries no accepted value or certificate. Its recipient
    // retrieves the outstanding work from the configured return route.
    pub fn ask(&self, peer: Member, action: Action) -> Result<Reply> {
        let key = checksum(b"taktvale-region-poll-v1\0", (self.me, peer, &action));
        *self.intent.lock().unwrap() = Some((peer, key.clone(), action));
        let reply = self.call(peer, Query::Poll(key));
        *self.intent.lock().unwrap() = None;
        reply
    }

    fn handle(&self, peer: Member, query: Query) -> Result<Reply> {
        match query {
            Query::Probe => Ok(Reply::Pulse(self.pulse(peer)?)),
            Query::Fetch {
                slots,
                head,
                through,
            } => {
                let replica = self.local()?;
                let through = through.unwrap_or(replica.len());
                if !(slots..=replica.len()).contains(&through) {
                    return Err(invalid("unavailable_prefix"));
                }
                let suffix = replica.suffix(slots, &head)?;
                let entries = suffix[..PAGE.min(through - slots)].to_vec();
                Ok(Reply::Suffix { through, entries })
            }
            Query::Refresh => {
                if self.watch.is_some() {
                    // The monitor continues a long transfer. A notification
                    // consumes one page and never acknowledges a partial copy.
                    if self.pull_page(peer, None)?.is_some() {
                        return Ok(Reply::Refused);
                    }
                } else {
                    self.pull(peer)?;
                }
                Ok(Reply::Current)
            }
            Query::Check(key) => {
                let current = self.intent.lock().unwrap();
                match &*current {
                    Some((to, token, work)) if *to == peer && *token == key => {
                        Ok(Reply::Intent(work.clone()))
                    }
                    _ => Err(invalid("expired_poll")),
                }
            }
            Query::Poll(key) => {
                let Reply::Intent(work) = self.call(peer, Query::Check(key.clone()))? else {
                    return Err(invalid("unknown_poll"));
                };
                if key != checksum(b"taktvale-region-poll-v1\0", (peer, self.me, &work)) {
                    return Err(invalid("wrong_poll"));
                }
                let mut replica = self.local()?;
                match work {
                    Action::Prepare {
                        parent,
                        ballot,
                        takeover,
                    } if ballot.member == peer => {
                        if takeover && !self.endorse(&replica, peer)? {
                            return Err(invalid("owner_not_missing"));
                        }
                        Ok(Reply::Round(replica.prepare(&parent, ballot)?))
                    }
                    Action::Accept(vote) if vote.ballot.member == peer => {
                        replica.accept(&vote)?;
                        Ok(Reply::Accepted)
                    }
                    _ => Err(invalid("wrong_proposer")),
                }
            }
        }
    }

    fn respond(&self, tcp: TcpStream) -> Result<()> {
        let mut stream = self.transport.accept(tcp, Endpoint::Voter)?;
        let msg: Message<Query> = stream.read(REQUEST)?;
        if !stream.permits(msg.from) || !self.matches(&msg) {
            return Err(invalid("wrong_cluster"));
        }
        let reply = self.handle(msg.from, msg.body).unwrap_or(Reply::Refused);
        stream.reply(&self.message(msg.from, reply), RESPONSE)
    }

    pub fn listen<T>(
        &self,
        listener: TcpListener,
        supervisor: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        self.listen_at(listener, Self::respond, || self.monitor(supervisor))
    }

    pub(super) fn listen_at<T>(
        &self,
        listener: TcpListener,
        handle: fn(&Self, TcpStream) -> Result<()>,
        supervisor: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        connections(listener, |tcp| handle(self, tcp), supervisor)
    }
}

pub(super) fn connections<T>(
    listener: TcpListener,
    handle: impl Fn(TcpStream) -> Result<()> + Sync,
    supervisor: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let addr = listener.local_addr()?;
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let _shutdown = Shutdown(&stop, addr);
        for _ in 0..WORKERS {
            scope.spawn(|| {
                while !stop.load(Ordering::Acquire) {
                    let stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(e)
                            if matches!(
                                e.kind(),
                                ErrorKind::Interrupted
                                    | ErrorKind::ConnectionAborted
                                    | ErrorKind::ConnectionReset
                                    | ErrorKind::TimedOut
                            ) =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    };
                    if !stop.load(Ordering::Acquire) {
                        let _ = handle(stream);
                    }
                }
            });
        }
        supervisor()
    })
}
