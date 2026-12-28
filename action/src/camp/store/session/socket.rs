//! The single writer services at most one request per peer per turn.
//! Partial reads or a stalled consumer must never block another builder.
use super::{
    host::Authority,
    wire::{REQUEST, RequestFrame},
    *,
};
use crate::admission::{Admission, Permit};
use crate::replication::{Feed, Source};
use std::{
    io::{ErrorKind, Read, Write},
    net::TcpListener,
    thread,
    time::Instant,
};
const PEERS: usize = 12;
const IDLE: Duration = Duration::from_secs(30);
const SECOND: Duration = Duration::from_secs(1);

struct Peer {
    stream: TcpStream,
    assigned: Option<Permit>,
    role: Option<Role>,
    request: [u8; REQUEST],
    pending: Option<RequestFrame>,
    received: usize,
    output: Vec<u8>,
    sent: usize,
    close: bool,
    deadline: Instant,
}
impl Peer {
    fn open(stream: TcpStream, assigned: Option<Permit>) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            assigned,
            role: None,
            request: [0; REQUEST],
            received: 0,
            pending: None,
            output: vec![],
            sent: 0,
            close: false,
            deadline: Instant::now() + TIMEOUT,
        })
    }
    fn receive(&mut self) -> bool {
        if Instant::now() >= self.deadline || self.assigned.as_ref().is_some_and(Permit::closed) {
            return false;
        }
        if self.pending.is_some() || !self.output.is_empty() {
            return true;
        }
        match self.stream.read(&mut self.request[self.received..]) {
            Ok(0) => false,
            Ok(n) => {
                if self.received == 0 {
                    self.deadline = Instant::now() + TIMEOUT;
                }
                self.received += n;
                if self.received == REQUEST {
                    self.pending = RequestFrame::decode(&self.request).ok();
                    self.pending.is_some()
                } else {
                    true
                }
            }
            Err(e) => matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted),
        }
    }
    fn flush(&mut self) -> bool {
        if self.output.is_empty() {
            return true;
        }
        match self.stream.write(&self.output[self.sent..]) {
            Ok(0) => false,
            Ok(n) => {
                self.sent += n;
                if self.sent == self.output.len() {
                    self.output.clear();
                    self.sent = 0;
                    self.deadline = Instant::now() + IDLE;
                    return !self.close;
                }
                true
            }
            Err(e) => matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted),
        }
    }
}

pub struct Server {
    listener: Admission,
    next_order: [Option<Instant>; 2],
    authority: Authority,
    peers: Vec<Peer>,
    clock: Clock,
    next_tick: Option<Instant>,
    prepared: bool,
    observations: Option<Box<Feed>>,
}
impl Server {
    pub fn bind(store: Store, addr: SocketAddrV4, clock: Clock) -> io::Result<Self> {
        check_address(addr)?;
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        Self::serve(store, clock, Admission::Local(listener), None)
    }
    pub(crate) fn serve(
        store: Store,
        clock: Clock,
        listener: Admission,
        observations: Option<Box<Feed>>,
    ) -> io::Result<Self> {
        Ok(Self {
            next_order: [None; 2],
            listener,
            authority: Authority::new(store, clock)?,
            peers: Vec::with_capacity(PEERS),
            clock,
            next_tick: None,
            prepared: false,
            observations,
        })
    }
    /// Start an optional, trusted loopback feed on a separate port.
    /// The final response window is shared by all readers. Choose zero for
    /// a single nonblocking pass, or up to two seconds for graceful shutdown.
    pub fn enable_observations(&mut self, port: u16, grace: Duration) -> io::Result<u16> {
        Feed::enable(&mut self.observations, &self.listener, port, grace)
    }
    pub fn local_addr(&self) -> io::Result<SocketAddrV4> {
        match self.listener.local_addr()? {
            SocketAddr::V4(v) => Ok(v),
            _ => Err(invalid("Expected IPv4 listener")),
        }
    }
    pub fn store(&self) -> &Store {
        self.authority.store()
    }
    /// Start recording from an exact input prefix before accepting players.
    pub fn record(&mut self, plan: Plan) -> io::Result<()> {
        self.authority.record(plan)
    }
    /// Publish a new file only if all committed inputs and receipts replay.
    pub fn export_recording(&self, path: &std::path::Path) -> io::Result<()> {
        self.authority.export_recording(path)
    }
    fn accept(&mut self) -> io::Result<()> {
        for _ in 0..PEERS {
            match self.listener.accept() {
                Ok((stream, assigned)) if self.peers.len() < PEERS => {
                    if let Ok(peer) = Peer::open(stream, assigned) {
                        self.peers.push(peer);
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::Interrupted
                            | ErrorKind::ConnectionAborted
                            | ErrorKind::ConnectionReset
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    fn roster(&mut self) {
        if self.clock == Clock::Race {
            let players =
                self.peers
                    .iter()
                    .filter(|p| !p.close)
                    .fold(0u8, |mask, p| match p.role {
                        Some(Role::Builder(i @ 1..=2)) => mask | (1 << (i - 1)),
                        _ => mask,
                    });
            self.authority.participants(players);
        }
    }
    fn turn(&mut self) -> io::Result<bool> {
        self.accept()?;
        self.peers.retain_mut(Peer::receive);
        self.roster();
        let mut active = false;
        for i in 0..self.peers.len() {
            let Some(msg) = self.peers[i].pending.take() else {
                continue;
            };
            let role = msg.role;
            let reject = match self.peers[i].role {
                _ if self.peers[i]
                    .assigned
                    .as_ref()
                    .is_some_and(|id| role != Role::Builder(u32::from(id.seat))) =>
                {
                    Some(Outcome::Forbidden)
                }
                _ if self.clock == Clock::Race
                    && !matches!(role, Role::Observer | Role::Builder(1..=2)) =>
                {
                    Some(Outcome::Forbidden)
                }
                Some(current) if role != current || msg.from.is_none() => Some(Outcome::Forbidden),
                None if msg.input.is_some()
                    || role == Role::Director && self.clock == Clock::Live =>
                {
                    Some(Outcome::Forbidden)
                }
                None if role != Role::Observer
                    && self.peers.iter().any(|other| other.role == Some(role)) =>
                {
                    Some(Outcome::Occupied)
                }
                _ => None,
            };
            if reject.is_none()
                && self.clock == Clock::Race
                && msg.input.is_some()
                && let Role::Builder(n @ 1..=2) = role
            {
                let next = &mut self.next_order[n as usize - 1];
                let now = Instant::now();
                if next.is_some_and(|due| now < due) {
                    self.peers[i].pending = Some(msg);
                    continue;
                }
                *next = Some(now + Duration::from_millis(100));
            }
            active = true;
            if let Some(outcome) = reject {
                let peer = &mut self.peers[i];
                self.authority.refuse(outcome, &mut peer.output)?;
                peer.close = true;
            } else {
                self.peers[i].role = Some(role);
                self.roster();
                self.authority.respond(msg, &mut self.peers[i].output)?;
            }
            let peer = &mut self.peers[i];
            peer.received = 0;
            peer.deadline = Instant::now() + TIMEOUT;
        }
        self.peers.retain_mut(Peer::flush);
        self.roster();
        if self.authority.ticking()
            && self
                .peers
                .iter()
                .any(|p| matches!(p.role, Some(Role::Builder(_))))
        {
            let now = Instant::now();
            let due = self.next_tick.get_or_insert(now + SECOND);
            if now >= *due {
                self.authority.advance()?;
                *due = now + SECOND;
            }
        } else {
            self.next_tick = None;
        }
        if let Some(feed) = &mut self.observations {
            let store = self.authority.store();
            feed.poll(Source::Alder(store.camp(), store.cursor()));
        }
        Ok(active)
    }

    /// Finish any interrupted live delivery before announcing the starting tip.
    pub fn prepare(&mut self) -> io::Result<()> {
        if !self.prepared {
            self.authority.start()?;
            self.prepared = true;
        }
        Ok(())
    }
    /// Dispose of the server after any error. A durable write might have
    /// committed even when the peer received no response.
    pub fn run(&mut self, mut stop: impl FnMut() -> bool) -> io::Result<()> {
        self.prepare()?;
        while !stop() {
            if !self.turn()? {
                thread::park_timeout(Duration::from_millis(if self.peers.is_empty() {
                    25
                } else {
                    4
                }));
            }
        }
        if let Some(feed) = self.observations.take() {
            let store = self.authority.store();
            feed.finish(Source::Alder(store.camp(), store.cursor()));
        }
        Ok(())
    }
}
