//! One length-delimited request per connection on trusted loopback routes.
//! No voter lock is held across a peer call.
use super::{
    Member, Result, checksum, invalid,
    monitor::{Pulse, Watch},
    replica::{Ballot, Chosen, Replica, Round, Vote},
};
use crate::party::{address, configure, read_before, read_slice_before};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::{ErrorKind, Write},
    net::{SocketAddrV4, TcpListener, TcpStream},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const WORKERS: usize = 4;
const PROBE: Duration = Duration::from_millis(200);
const CONNECT: Duration = Duration::from_millis(750);
const RPC: Duration = Duration::from_secs(20);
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
    Fetch { slots: usize, head: String },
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
    Suffix(Vec<Chosen>),
    Current,
    Intent(Action),
    Round(Round),
    Accepted,
    Refused,
}

pub(super) fn write<T: Serialize>(stream: &mut TcpStream, message: &T, limit: usize) -> Result<()> {
    let bytes = serde_json::to_vec(message)?;
    if bytes.len() > limit {
        return Err(invalid("frame_limit"));
    }
    stream.write_all(&(bytes.len() as u32).to_le_bytes())?;
    stream.write_all(&bytes)
}

pub(super) fn read<T: DeserializeOwned>(
    stream: &mut TcpStream,
    limit: usize,
    budget: Duration,
) -> Result<T> {
    let end = Instant::now() + budget;
    let n = u32::from_le_bytes(read_before(stream, end)?) as usize;
    if n > limit {
        return Err(invalid("frame_limit"));
    }
    let mut bytes = vec![0; n];
    read_slice_before(stream, end, &mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) struct Network {
    pub me: Member,
    ports: [u16; 3],
    cluster: String,
    replica: Mutex<Replica>,
    // Serialize all local rounds without blocking peer listeners or holding voter state.
    pub coordinator: Mutex<()>,
    pub watch: Option<Mutex<Watch>>,
    pub peer_wait: Duration,
    intent: Mutex<Option<(Member, String, Action)>>,
}

struct Shutdown<'a>(&'a AtomicBool, SocketAddrV4);

impl Drop for Shutdown<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        // Also wake acceptors if the supervisor unwinds. No idle polling.
        for _ in 0..WORKERS {
            let _ = TcpStream::connect_timeout(&self.1.into(), CONNECT);
        }
    }
}

impl Network {
    pub fn new(me: Member, ports: [u16; 3], replica: Replica) -> Result<Self> {
        if ports.contains(&0) || (0..3).any(|n| ports[..n].contains(&ports[n])) {
            return Err(invalid("invalid_routes"));
        }
        Ok(Self {
            me,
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
        let mut stream = TcpStream::connect_timeout(&addr.into(), connect)?;
        configure(&stream)?;
        if wait < crate::party::TIMEOUT {
            stream.set_write_timeout(Some(wait))?;
        }
        write(&mut stream, &self.message(peer, query), REQUEST)?;
        let msg: Message<Reply> = read(&mut stream, limit, wait)?;
        if !self.matches(&msg) || msg.from != peer {
            return Err(invalid("wrong_peer"));
        }
        Ok(msg.body)
    }

    pub fn probe(&self, peer: Member) -> Option<Pulse> {
        match self.call(peer, Query::Probe) {
            Ok(Reply::Pulse(pulse)) => Some(pulse),
            _ => None,
        }
    }

    pub fn pull(&self, peer: Member) -> Result<()> {
        let query = {
            let replica = self.local()?;
            Query::Fetch {
                slots: replica.len(),
                head: replica.active.head.clone(),
            }
        };
        let Reply::Suffix(entries) = self.call(peer, query)? else {
            return Err(invalid("unavailable_prefix"));
        };
        self.local()?.learn(&entries)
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
            Query::Fetch { slots, head } => Ok(Reply::Suffix(self.local()?.suffix(slots, &head)?)),
            Query::Refresh => {
                self.pull(peer)?;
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

    fn respond(&self, mut stream: TcpStream) -> Result<()> {
        configure(&stream)?;
        let msg: Message<Query> = read(&mut stream, REQUEST, Duration::from_secs(3))?;
        if !self.matches(&msg) {
            return Err(invalid("wrong_cluster"));
        }
        let reply = self.handle(msg.from, msg.body).unwrap_or(Reply::Refused);
        write(&mut stream, &self.message(msg.from, reply), RESPONSE)
    }

    pub fn listen<T>(&self, supervisor: impl FnOnce() -> Result<T>) -> Result<T> {
        self.listen_at(self.ports[self.me as usize], Self::respond, || {
            self.monitor(supervisor)
        })
    }

    pub(super) fn listen_at<T>(
        &self,
        port: u16,
        handle: fn(&Self, TcpStream) -> Result<()>,
        supervisor: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let addr = address(port);
        let listener = TcpListener::bind(addr)?;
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
                            let _ = handle(self, stream);
                        }
                    }
                });
            }
            supervisor()
        })
    }
}
