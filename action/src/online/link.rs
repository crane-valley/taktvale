mod lease;
use super::{
    identity::{HOST, Identity, RELAY},
    invalid,
    transport::{self, Inbox, Route, Wire},
};
use std::{
    io::{self, ErrorKind, Read},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use taktvale_host::admission::{Admission, Permit};
use taktvale_host::replication::Feed;

const SEATS: usize = 4;
const PLAYING: usize = 2;
const OBSERVING: usize = 1;
const NEGOTIATING: usize = 12;
const PER_ADDRESS: usize = 8;
const WORKERS: usize = SEATS * (PLAYING + OBSERVING) + NEGOTIATING;

#[derive(Default)]
struct Handshakes(Vec<Weak<IpAddr>>);

impl Handshakes {
    fn reserve(&mut self, ip: IpAddr) -> Option<Arc<IpAddr>> {
        let ip = match ip.to_canonical() {
            IpAddr::V6(addr) => IpAddr::V6((u128::from(addr) & (u128::MAX << 64)).into()),
            v4 => v4,
        };
        self.0.retain(|entry| entry.strong_count() > 0);
        if self.0.len() >= NEGOTIATING
            || self
                .0
                .iter()
                .filter_map(Weak::upgrade)
                .filter(|a| **a == ip)
                .count()
                >= PER_ADDRESS
        {
            return None;
        }
        let slot = Arc::new(ip);
        self.0.push(Arc::downgrade(&slot));
        Some(slot)
    }
}

type Sender = SyncSender<(TcpStream, Permit)>;

#[derive(Clone)]
struct Readers {
    tx: Sender,
    open: Weak<AtomicUsize>,
}

#[derive(Default)]
struct Tunnels(Mutex<[[Weak<()>; PLAYING]; SEATS * 2]>);

impl Tunnels {
    fn claim(&self, lane: u8, limit: usize, tunnel: &Arc<()>) -> io::Result<()> {
        let mut lanes = self
            .0
            .lock()
            .map_err(|_| invalid("Room admission stopped"))?;
        let slot = lanes[usize::from(lane) - 1]
            .iter_mut()
            .take(limit)
            .find(|slot| slot.strong_count() == 0)
            .ok_or_else(|| invalid("This seat is already connected"))?;
        *slot = Arc::downgrade(tunnel);
        Ok(())
    }
}

#[derive(Clone)]
struct Queue {
    tx: Sender,
    readers: Option<Readers>,
    open: Weak<AtomicUsize>,
    tunnels: Arc<Tunnels>,
}

pub(super) struct Active {
    errors: Arc<AtomicUsize>,
    readers: Option<Arc<AtomicUsize>>,
    lost: Arc<AtomicBool>,
}

impl Active {
    pub fn interrupted(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    // Drop the game and its admission queue first. Only established tunnels
    // retain this marker, so unused relay reservations never delay shutdown.
    pub fn drain(self) -> (Delivery, Option<Delivery>) {
        let start = Instant::now();
        let mut players = Delivery::wait(&self.errors, start + Duration::from_secs(5));
        players.drained &= !self.interrupted();
        let readers = self
            .readers
            .as_ref()
            .map(|errors| Delivery::wait(errors, start + Duration::from_secs(1)));
        (players, readers)
    }
}

#[derive(serde::Serialize)]
pub(super) struct Delivery {
    pub drained: bool,
    pub transport_errors: usize,
}

impl Delivery {
    fn wait(errors: &Arc<AtomicUsize>, until: Instant) -> Self {
        while Arc::strong_count(errors) > 1 && Instant::now() < until {
            thread::sleep(Duration::from_millis(2));
        }
        Self {
            drained: Arc::strong_count(errors) == 1,
            transport_errors: errors.load(Ordering::Acquire),
        }
    }
}

// The acceptor exists only for this connect. A local race can at most prevent
// this join: never hand an unrelated socket to the simulation as this seat.
fn socket_pair() -> io::Result<(TcpStream, TcpStream)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let client = TcpStream::connect_timeout(&listener.local_addr()?, Duration::from_secs(1))?;
    let (server, peer) = listener.accept()?;
    if client.local_addr()? != peer {
        return Err(invalid("Local channel collision"));
    }
    Ok((client, server))
}
fn admit(
    id: &Identity,
    queue: &Queue,
    route: Route,
    expected: Option<u8>,
    handshake: Option<Arc<IpAddr>>,
) -> io::Result<()> {
    let (mut channel, _, lane) = transport::accept(id, route, HOST, expected)?;
    let tunnel = Arc::new(());
    let (tx, seat, open) = if lane > id.seats() {
        let readers = queue
            .readers
            .as_ref()
            .ok_or_else(|| invalid("No observations"))?;
        queue.tunnels.claim(lane, OBSERVING, &tunnel)?;
        (&readers.tx, lane - id.seats(), &readers.open)
    } else {
        queue.tunnels.claim(lane, PLAYING, &tunnel)?;
        (&queue.tx, lane, &queue.open)
    };
    drop(handshake);
    transport::start(&mut channel)?;
    let active = open.upgrade().ok_or_else(|| invalid("Game stopped"))?;
    let permit = Permit::new(seat, Arc::downgrade(&tunnel));
    let (local, server) = socket_pair()?;
    tx.try_send((server, permit))
        .map_err(|_| invalid("Game admission queue full"))?;
    let result = transport::play(channel, local);
    if result.is_err() {
        active.fetch_add(1, Ordering::Release);
    }
    result
}

fn listen(
    listener: TcpListener,
    stop: impl Fn() -> bool,
    task: impl Fn(Wire, Arc<IpAddr>) -> io::Result<()> + Send + Sync + 'static,
) -> io::Result<()> {
    let task = Arc::new(task);
    let mut handshakes = Handshakes::default();
    let mut workers: Vec<JoinHandle<()>> = Vec::new();
    listener.set_nonblocking(true)?;
    let mut retrying = false;
    while !stop() {
        let (socket, remote) = match listener.accept() {
            Ok(pair) => {
                retrying = false;
                pair
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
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
            Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => {
                return Err(e);
            }
            // accept can report per-connection network errors or a transient
            // limit on open handles. Preserve the already authenticated pairs.
            Err(e) => {
                if !retrying {
                    eprintln!("Room listener will retry: {e}");
                }
                retrying = true;
                thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        workers.retain(|job| !job.is_finished());
        if workers.len() >= WORKERS {
            continue;
        }
        let Some(slot) = handshakes.reserve(remote.ip()) else {
            thread::sleep(Duration::from_millis(2));
            continue;
        };
        let work = task.clone();
        match thread::Builder::new()
            .name("play-peer".into())
            .spawn(move || {
                // A rejected or interrupted handshake must not stop a game.
                let _ = Wire::new(socket).and_then(|raw| work(raw, slot));
            }) {
            Ok(job) => workers.push(job),
            Err(e) => {
                eprintln!("Unable to admit a new peer: {e}");
                thread::sleep(Duration::from_millis(250));
            }
        }
    }
    Ok(())
}

pub(super) enum Entrance {
    Listen(TcpListener),
    Relay(Vec<SocketAddr>),
}
pub(super) struct Opened {
    pub admission: Admission,
    pub observations: Option<Box<Feed>>,
    pub active: Active,
    pub endpoint: SocketAddr,
}

// Eight idle routes can otherwise consume the whole per-address handshake
// allowance together. Renew each before the relay's 20 s reservation expires.
fn renewal_wait(lane: u8, age: Duration) -> Duration {
    Duration::from_millis(14_000 + 250 * u64::from(lane)).saturating_sub(age)
}

impl Entrance {
    pub fn open(self, id: Arc<Identity>) -> io::Result<Opened> {
        id.require(HOST)?;
        let active = Active {
            errors: Arc::new(AtomicUsize::new(0)),
            readers: (id.routes() > id.seats()).then(|| Arc::new(AtomicUsize::new(0))),
            lost: Arc::new(AtomicBool::new(false)),
        };
        let (tx, receiver) = sync_channel(8);
        let (readers, observations) = if let Some(errors) = &active.readers {
            let (tx, rx) = sync_channel(SEATS);
            (
                Some(Readers {
                    tx,
                    open: Arc::downgrade(errors),
                }),
                Some(Feed::invited(rx)),
            )
        } else {
            (None, None)
        };
        let queue = Queue {
            tx,
            readers,
            open: Arc::downgrade(&active.errors),
            tunnels: Arc::default(),
        };
        let endpoint;
        match self {
            Self::Listen(listener) => {
                endpoint = listener.local_addr()?;
                thread::Builder::new()
                    .name("play-admission".into())
                    .spawn(move || {
                        let open = queue.open.clone();
                        if let Err(error) = listen(
                            listener,
                            || open.strong_count() == 0,
                            move |socket, slot| {
                                admit(&id, &queue, Route::Direct(socket), None, Some(slot))
                            },
                        ) {
                            eprintln!("Room admission stopped: {error}");
                        }
                    })?;
            }
            Self::Relay(addresses) => {
                let (session, addr) = lease::monitor(&id, &addresses, &active)?;
                endpoint = addr;
                let mut pending = vec![];
                for lane in 1..=id.routes() {
                    let peer = transport::register(&id, &[endpoint], lane, &session)?;
                    pending.push((lane, peer, Instant::now()));
                }
                if active.interrupted() {
                    return Err(invalid("Lost the host reservation"));
                }
                for (lane, first, registered) in pending {
                    let queue = queue.clone();
                    let id = id.clone();
                    thread::Builder::new()
                        .name(format!("play-lane-{lane}"))
                        .spawn(move || {
                            let mut pending = Some(first);
                            while queue.open.strong_count() > 0 {
                                let (peer, age) = match pending.take() {
                                    Some(first) => (Ok(first), registered.elapsed()),
                                    None => (
                                        transport::register(&id, &[endpoint], lane, &session),
                                        Duration::ZERO,
                                    ),
                                };
                                let wait = renewal_wait(lane, age);
                                if let Ok(route) = peer.and_then(|p| transport::paired(p, wait)) {
                                    let _ = admit(&id, &queue, route, Some(lane), None);
                                }
                                thread::sleep(Duration::from_millis(250));
                            }
                        })?;
                }
            }
        }
        Ok(Opened {
            admission: Admission::Online(receiver),
            observations,
            active,
            endpoint,
        })
    }
}

struct Waiting {
    owner: Option<Weak<lease::Session>>,
    peer: Inbox,
    since: Instant,
}
impl Waiting {
    fn alive(&self) -> bool {
        if self
            .owner
            .as_ref()
            .is_some_and(|room| room.strong_count() == 0)
        {
            return false;
        }
        let budget = if self.owner.is_some() { 20 } else { 5 };
        self.since.elapsed() < Duration::from_secs(budget)
            && self
                .peer
                .sock
                .socket
                .peek(&mut [0; 1])
                .is_err_and(|e| e.kind() == ErrorKind::WouldBlock)
    }
}

struct Pair {
    owner: Weak<lease::Session>,
    displaced: AtomicBool,
}

#[derive(Default)]
struct Slot {
    pending: Option<Waiting>,
    paired: Weak<Pair>,
}

#[derive(Default)]
struct Matches {
    host: lease::Owner,
    slots: [Mutex<Slot>; SEATS * 2],
}

impl Matches {
    fn meet(&self, id: &Identity, wire: Wire, handshake: Arc<IpAddr>) -> io::Result<()> {
        let (mut peer, member, lane) = transport::accept(id, wire, RELAY, None)?;
        let host = member == HOST;
        let owner = if host {
            let mut session = [0; 16];
            peer.read_exact(&mut session)?;
            if lane == 0 {
                drop(handshake);
                return self.host.hold(peer, session);
            }
            Some(self.host.reservation(session)?)
        } else {
            None
        };
        drop(handshake);
        let mut slot = self.slots[usize::from(lane) - 1]
            .lock()
            .map_err(|_| invalid("Pairing interrupted"))?;
        if let Some(pair) = slot.paired.upgrade() {
            if pair.owner.strong_count() != 0 {
                return Err(invalid("This relay seat is in use"));
            }
            // Losing control does not mean the last response has drained.
            // Interrupt an orphaned stream only when the seat is reclaimed.
            pair.displaced.store(true, Ordering::Release);
        }
        let partner = slot.pending.take().filter(Waiting::alive);
        if partner
            .as_ref()
            .is_some_and(|other| other.owner.is_some() == host)
        {
            slot.pending = partner;
            return Err(invalid("Duplicate relay arrival"));
        }
        transport::ready(&mut peer)?;
        let Some(other) = partner else {
            peer.sock.socket.set_nonblocking(true)?;
            slot.pending = Some(Waiting {
                owner,
                peer,
                since: Instant::now(),
            });
            return Ok(());
        };
        let pair = Arc::new(Pair {
            owner: owner
                .or(other.owner)
                .ok_or_else(|| invalid("Missing host"))?,
            displaced: AtomicBool::new(false),
        });
        slot.paired = Arc::downgrade(&pair);
        drop(slot);
        other.peer.sock.socket.set_nonblocking(false)?;
        let (host, player) = if host {
            (peer, other.peer)
        } else {
            (other.peer, peer)
        };
        transport::pair(host, player, || pair.displaced.load(Ordering::Acquire))
    }
}

pub(super) fn relay(
    id: Arc<Identity>,
    listener: TcpListener,
    stopped: impl Fn() -> bool,
) -> io::Result<()> {
    id.require(RELAY)?;
    let pairs = Matches::default();
    listen(listener, stopped, move |socket, slot| {
        pairs.meet(&id, socket, slot)
    })
}

#[cfg(test)]
mod tests;
