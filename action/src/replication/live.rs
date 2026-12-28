//! Read-only feeds for trusted loopback and certificate-bound room routes.
//! Observations never share a socket or command parser with a player.
use super::*;
use crate::{
    admission::Admission,
    party::{TIMEOUT, address},
};
use std::{
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const HELLO: &[u8; 4] = b"TVR1";
const PEERS: usize = 8;
const FINAL: u16 = 1 << 15;
const INTERVAL: Duration = Duration::from_millis(50);
const IDLE: Duration = Duration::from_secs(30);

fn connection() -> io::Result<u64> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos() as u64;
    LAST.try_update(Ordering::Relaxed, Ordering::Relaxed, |prev| {
        prev.max(now).checked_add(1)
    })
    .map(|prev| prev.max(now) + 1)
    .map_err(|_| invalid("Observation channel exhausted"))
}

pub(crate) struct Feed {
    listener: Admission,
    peers: Vec<Peer>,
    grace: Duration,
}

impl Feed {
    pub(crate) fn enable(
        slot: &mut Option<Box<Self>>,
        admission: &Admission,
        port: u16,
        grace: Duration,
    ) -> io::Result<u16> {
        if grace > Duration::from_secs(2) {
            return Err(invalid("Observation shutdown window exceeds two seconds"));
        }
        if slot.is_some() || !matches!(admission, Admission::Local(_)) {
            return Err(invalid(
                "Observations require a local host with no active feed",
            ));
        }
        let listener = TcpListener::bind(address(port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        *slot = Some(Box::new(Self {
            listener: Admission::Local(listener),
            peers: Vec::new(),
            grace,
        }));
        Ok(port)
    }

    #[cfg(feature = "online-play")]
    pub(crate) fn invited(
        peers: std::sync::mpsc::Receiver<(TcpStream, crate::admission::Permit)>,
    ) -> Box<Self> {
        Box::new(Self {
            listener: Admission::Online(peers),
            peers: Vec::new(),
            grace: Duration::from_secs(1),
        })
    }

    pub(crate) fn poll(&mut self, source: Source<'_>) {
        let now = Instant::now();
        for _ in self.peers.len()..PEERS {
            let Ok((socket, permit)) = self.listener.accept() else {
                break;
            };
            if permit.as_ref().is_none_or(|p| !p.closed())
                && let Ok(peer) = Peer::new(socket, permit.map(|p| p.seat), now)
            {
                self.peers.push(peer);
            }
        }
        self.peers
            .retain_mut(|peer| peer.step(now, source, false).is_ok());
    }

    // After all game traffic has completed, allow one last poll per established
    // viewer. All peers share one deadline, including any backlogged writers.
    pub(crate) fn finish(mut self, source: Source<'_>) {
        self.peers.retain(|p| p.publisher.is_some());
        let deadline = Instant::now() + self.grace;
        while !self.peers.is_empty() {
            let now = Instant::now();
            self.peers.retain_mut(|peer| {
                peer.step(now, source, true).is_ok()
                    && !(peer.final_reply && peer.output.is_empty())
            });
            if self.peers.is_empty() || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

struct Peer {
    socket: TcpStream,
    seat: Option<u8>,
    publisher: Option<Publisher>,
    request: [u8; ACK_BYTES],
    used: usize,
    output: Vec<u8>,
    sent: usize,
    final_reply: bool,
    deadline: Instant,
    next: Instant,
}

impl Peer {
    fn new(socket: TcpStream, seat: Option<u8>, now: Instant) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        socket.set_nodelay(true)?;
        Ok(Self {
            socket,
            seat,
            publisher: None,
            request: [0; ACK_BYTES],
            used: 0,
            output: Vec::new(),
            sent: 0,
            final_reply: false,
            deadline: now + TIMEOUT,
            next: now,
        })
    }

    fn respond(&mut self, source: Source<'_>, ending: bool) -> io::Result<()> {
        let publisher = if let Some(current) = &mut self.publisher {
            current.acknowledge(&self.request)?;
            current
        } else {
            let game = match source {
                Source::Emberford(_) => Game::Emberford,
                Source::Alder(_, _) => Game::Alder,
            };
            let mut r = binary::Reader::new(&self.request);
            if &r.array::<4>()? != HELLO || r.byte()? != game as u8 {
                return Err(invalid("Unknown observation handshake"));
            }
            let sub = Subscription::new(game, r.byte()?, usize::from(r.u16()?))?;
            if self.seat.is_some_and(|seat| seat != sub.seat) {
                return Err(invalid("The observation must match the invited seat"));
            }
            if r.array::<12>()? != [0; 12] {
                return Err(invalid("Reserved observation handshake bytes"));
            }
            r.finish()?;
            self.publisher
                .insert(Publisher::new(Channel::new(sub, connection()?)?))
        };
        let packet = publisher.publish(source)?.unwrap_or_default();
        let length = packet.len() as u16 | if ending { FINAL } else { 0 };
        self.final_reply = ending;
        self.output.extend_from_slice(&length.to_le_bytes());
        self.output.extend_from_slice(&packet);
        Ok(())
    }

    // At most one read, one bounded projection and one write per host pass.
    fn step(&mut self, now: Instant, source: Source<'_>, ending: bool) -> io::Result<()> {
        if now >= self.deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        if self.output.is_empty() {
            if !ending && now < self.next {
                return Ok(());
            }
            match self.socket.read(&mut self.request[self.used..]) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    if self.used == 0 {
                        self.deadline = now + TIMEOUT;
                    }
                    self.used += n;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
            if self.used != self.request.len() {
                return Ok(());
            }
            self.respond(source, ending)?;
            self.used = 0;
            self.next = now + INTERVAL;
            self.deadline = now + TIMEOUT;
        }
        match self.socket.write(&self.output[self.sent..]) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => {
                self.sent += n;
                if self.sent == self.output.len() {
                    self.output.clear();
                    self.sent = 0;
                    self.deadline = now + IDLE;
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => (),
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

/// Trusted loopback reader. Reconnect after any I/O or framing error.
pub struct Subscriber {
    stream: Option<TcpStream>,
    receiver: Receiver,
}

fn read_packet(stream: &mut impl Read, budget: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut length = [0; 2];
    stream.read_exact(&mut length)?;
    let word = u16::from_le_bytes(length);
    let len = usize::from(word & !FINAL);
    if len > budget {
        return Err(invalid("Oversized observation reply"));
    }
    let mut packet = vec![0; len];
    stream.read_exact(&mut packet)?;
    Ok((packet, word & FINAL != 0))
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Sample {
    /// Explicit end of feed. An incomplete reply or an abrupt disconnect is an error.
    pub ended: bool,
    pub payload_bytes: usize,
    pub update: Option<Update>,
}

impl Subscriber {
    pub fn connect(port: u16, sub: Subscription) -> io::Result<(Self, Sample)> {
        let mut stream = TcpStream::connect_timeout(&address(port).into(), TIMEOUT)?;
        // The host can be waiting for game receipts even with an active reader.
        stream.set_read_timeout(Some(IDLE))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.set_nodelay(true)?;
        let (receiver, first) = Receiver::subscribe(&mut stream, sub)?;
        Ok((
            Self {
                stream: Some(stream),
                receiver,
            },
            first,
        ))
    }

    pub fn view(&self) -> &View {
        self.receiver.view().expect("Connected with a full image")
    }

    pub fn request_full(&mut self) {
        self.receiver.request_full();
    }

    pub fn poll(&mut self) -> io::Result<Sample> {
        // A short read leaves no safe next message boundary.
        let mut stream = self
            .stream
            .take()
            .ok_or_else(|| invalid("Reconnect to the observation feed"))?;
        let sample = self.receiver.read_sample(&mut stream)?;
        if !sample.ended {
            self.stream = Some(stream);
        }
        Ok(sample)
    }
}

impl Receiver {
    pub(crate) fn subscribe(
        stream: &mut (impl Read + Write),
        sub: Subscription,
    ) -> io::Result<(Self, Sample)> {
        stream.write_all(&binary::fixed::<ACK_BYTES>(|out| {
            out.put(HELLO)?;
            out.byte(sub.game as u8)?;
            out.byte(sub.seat)?;
            out.u16(sub.budget as u16)?;
            out.put(&[0; 12])
        })?)?;
        stream.flush()?;
        let (packet, ended) = read_packet(stream, sub.budget)?;
        if ended {
            return Err(invalid("Unexpected final handshake"));
        }
        let mut r = binary::Reader::new(&packet);
        r.take(8)?;
        let mut receiver = Receiver::new(Channel::new(sub, r.u64()?)?);
        let update = receiver.receive(&packet)?;
        if !matches!(update, Update::Applied { baseline: 0, .. }) {
            return Err(invalid("Expected initial observation image"));
        }
        Ok((
            receiver,
            Sample {
                ended,
                payload_bytes: packet.len(),
                update: Some(update),
            },
        ))
    }

    pub(crate) fn read_sample(&mut self, stream: &mut (impl Read + Write)) -> io::Result<Sample> {
        stream.write_all(&self.acknowledgement())?;
        stream.flush()?;
        let (packet, ended) = read_packet(stream, self.channel.subscription.budget)?;
        let update = if packet.is_empty() {
            if self.refresh {
                return Err(invalid("Expected an observation refresh"));
            }
            None
        } else {
            Some(self.receive(&packet)?)
        };
        Ok(Sample {
            ended,
            payload_bytes: packet.len(),
            update,
        })
    }
}
