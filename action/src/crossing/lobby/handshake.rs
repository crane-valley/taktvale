use super::*;

const HELLO: usize = 73;
const WELCOME: usize = HELLO + 6;
const PENDING: usize = 8;
const POLL: Duration = Duration::from_millis(12);

#[derive(Clone, Copy)]
pub(super) struct Roster {
    pub player: bool,
    mask: u8,
}

impl Roster {
    pub(super) fn new(role: Host, guests: &[u8]) -> io::Result<Self> {
        if role == Host::Offline || !(1..=4).contains(&guests.len()) {
            return Err(invalid("Expected a host and one to four guests"));
        }
        let mut roster = Self {
            player: role == Host::Player,
            mask: 0,
        };
        for &seat in guests {
            if !(1..=4).contains(&seat) || (roster.player && seat == 1) || roster.invited(seat) {
                return Err(invalid("Invalid or duplicate crossing seat"));
            }
            roster.mask |= 1 << (seat - 1);
        }
        Ok(roster)
    }

    pub fn invited(self, seat: u8) -> bool {
        (1..=4).contains(&seat) && self.mask & (1 << (seat - 1)) != 0
    }
}

pub(super) struct Scope {
    tick: u32,
    plan: [u8; 32],
    trace: [u8; 32],
}

impl Scope {
    pub fn new(live: &Live<'_>) -> io::Result<Self> {
        let (plan, trace) = live.lobby_scope()?;
        Ok(Self {
            plan,
            trace,
            tick: live.tick(),
        })
    }
    pub(super) fn hello(&self, seat: u8) -> [u8; HELLO] {
        let mut bytes = [0; HELLO];
        bytes[..4].copy_from_slice(b"TVL1");
        bytes[4] = seat;
        bytes[5..9].copy_from_slice(&self.tick.to_le_bytes());
        bytes[9..41].copy_from_slice(&self.plan);
        bytes[41..].copy_from_slice(&self.trace);
        bytes
    }
    pub(super) fn welcome(&self, seat: u8, roster: Roster, stop: u32) -> [u8; WELCOME] {
        let mut bytes = [0; WELCOME];
        bytes[..HELLO].copy_from_slice(&self.hello(seat));
        bytes[HELLO] = roster.mask;
        bytes[HELLO + 1] = u8::from(roster.player);
        bytes[HELLO + 2..].copy_from_slice(&stop.to_le_bytes());
        bytes
    }

    pub fn connect(
        &self,
        port: u16,
        seat: u8,
        wait: Duration,
        cancel: &AtomicBool,
        end: u32,
    ) -> io::Result<(TcpStream, Roster, u32)> {
        if port == 0 || !(1..=4).contains(&seat) {
            return Err(invalid("Choose a crossing port and seat 1 to 4"));
        }
        let deadline = join_deadline(wait, cancel)?;
        let addr = address(port).into();
        let mut s = loop {
            check(deadline, cancel)?;
            let attempt = remaining(deadline)?.min(Duration::from_millis(250));
            match TcpStream::connect_timeout(&addr, attempt) {
                Ok(s) => break s,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionRefused
                            | ErrorKind::TimedOut
                            | ErrorKind::WouldBlock
                            | ErrorKind::Interrupted
                    ) =>
                {
                    thread::sleep(remaining(deadline)?.min(Duration::from_millis(50)));
                }
                Err(e) => return Err(e),
            }
        };
        configure_peer(&s)?;
        let hello = self.hello(seat);
        send(&mut s, &hello, deadline)?;
        s.set_nonblocking(true)?;
        let mut reply = Packet::<WELCOME>::default();
        loop {
            check(deadline, cancel)?;
            if reply.poll(&mut s)? {
                break;
            }
            thread::sleep(POLL);
        }
        let bytes = reply.bytes;
        let roster = Roster {
            mask: bytes[HELLO],
            player: bytes[HELLO + 1] == 1,
        };
        let stop = u32::from_le_bytes(bytes[HELLO + 2..].try_into().expect("Fixed stop boundary"));
        if !roster.invited(seat)
            || roster.mask > 15
            || roster.player && roster.invited(1)
            || stop <= self.tick
            || stop > end
            || bytes != self.welcome(seat, roster, stop)
        {
            return Err(invalid("Invalid crossing welcome or start boundary"));
        }
        configure_peer(&s)?;
        Ok((s, roster, stop))
    }
}

/// Binds IPv4 loopback only. A port of zero requests a free local port.
pub struct Lobby<'a> {
    listener: TcpListener,
    port: u16,
    live: Live<'a>,
    scope: Scope,
    roster: Roster,
    stop: u32,
}

impl<'a> Lobby<'a> {
    pub fn bind(
        port: u16,
        role: Host,
        guests: &[u8],
        live: Live<'a>,
        stop: u32,
    ) -> io::Result<Self> {
        let roster = Roster::new(role, guests)?;
        let scope = Scope::new(&live)?;
        if stop <= live.tick() || stop > live.end() {
            return Err(invalid("Invalid crossing stop boundary"));
        }
        let listener = TcpListener::bind(address(port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        Ok(Self {
            listener,
            port,
            live,
            scope,
            roster,
            stop,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn accept(self, wait: Duration, cancel: &AtomicBool) -> io::Result<Party<'a>> {
        let deadline = join_deadline(wait, cancel)?;
        let mut pending: Vec<Entry> = Vec::with_capacity(PENDING);
        let mut peers: Peers = std::array::from_fn(|_| None);
        let mut mask = 0;
        while mask != self.roster.mask {
            check(deadline, cancel)?;
            mask = connected(&mut peers);
            for _ in pending.len()..PENDING {
                match self.listener.accept() {
                    Ok((stream, addr)) if addr.ip().is_loopback() => {
                        stream.set_nonblocking(true)?;
                        pending.push(Entry {
                            stream,
                            hello: Packet::default(),
                            expires: Instant::now() + TURN_BUDGET,
                        });
                    }
                    Ok(_) => continue,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            // A partial hello cannot hold up another seat. Drop rejected and
            // incomplete connections without changing the authoritative prefix.
            let mut i = 0;
            while i < pending.len() {
                let entry = &mut pending[i];
                if Instant::now() >= entry.expires {
                    pending.swap_remove(i);
                    continue;
                }
                match entry.hello.poll(&mut entry.stream) {
                    Ok(false) => {
                        i += 1;
                        continue;
                    }
                    Err(_) => {
                        pending.swap_remove(i);
                        continue;
                    }
                    Ok(true) => {}
                }
                let entry = pending.swap_remove(i);
                let seat = entry.hello.bytes[4];
                if !self.roster.invited(seat) || self.scope.hello(seat) != entry.hello.bytes {
                    continue;
                }
                let index = usize::from(seat - 1);
                if peers[index].is_some() {
                    mask = connected(&mut peers);
                }
                if peers[index].is_none() {
                    peers[index] = Some(entry.stream);
                    mask |= 1 << index;
                }
            }
            if mask == self.roster.mask {
                mask = connected(&mut peers);
            }
            if mask != self.roster.mask {
                thread::sleep(POLL);
            }
        }

        check(deadline, cancel)?;
        drop(self.listener);
        drop(pending);
        for (i, peer) in peers.iter_mut().enumerate() {
            if let Some(s) = peer {
                configure_peer(s)?;
                let welcome = self.scope.welcome(i as u8 + 1, self.roster, self.stop);
                send(s, &welcome, deadline)?;
            }
        }
        Ok(Party {
            start: self.scope.tick,
            stop: self.stop,
            live: self.live,
            roster: self.roster,
            seat: self.roster.player.then_some(1),
            link: Link::Host(peers),
            closed: false,
            receipts: 0,
        })
    }
}

// Once the hello is complete the client waits for a welcome. Data before
// then is out of phase. A closed seat can be reclaimed until play starts.
fn connected(peers: &mut Peers) -> u8 {
    let mut mask = 0;
    for (i, peer) in peers.iter_mut().enumerate() {
        if let Some(s) = peer {
            match s.peek(&mut [0; 1]) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    mask |= 1 << i
                }
                _ => *peer = None,
            }
        }
    }
    mask
}

struct Entry {
    stream: TcpStream,
    hello: Packet<HELLO>,
    expires: Instant,
}
struct Packet<const N: usize> {
    bytes: [u8; N],
    filled: usize,
}
impl<const N: usize> Default for Packet<N> {
    fn default() -> Self {
        Self {
            bytes: [0; N],
            filled: 0,
        }
    }
}
impl<const N: usize> Packet<N> {
    fn poll(&mut self, s: &mut TcpStream) -> io::Result<bool> {
        match s.read(&mut self.bytes[self.filled..]) {
            Ok(0) => Err(invalid("Crossing lobby closed")),
            Ok(n) => {
                self.filled += n;
                Ok(self.filled == N)
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }
}

fn join_deadline(wait: Duration, cancel: &AtomicBool) -> io::Result<Instant> {
    if wait.is_zero() || wait > LOBBY_BUDGET {
        return Err(invalid("Crossing lobby timeout out of range"));
    }
    let deadline = Instant::now() + wait;
    check(deadline, cancel)?;
    Ok(deadline)
}
fn check(deadline: Instant, cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            ErrorKind::Interrupted,
            "Crossing lobby cancelled",
        ));
    }
    remaining(deadline).map(|_| ())
}
