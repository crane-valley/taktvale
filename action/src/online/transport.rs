use super::{
    identity::{HOST, Identity, RELAY},
    invalid,
};
use rustls::{ClientConnection, ServerConnection, StreamOwned};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    thread,
    time::{Duration, Instant},
};

pub(super) const HANDSHAKE: Duration = Duration::from_secs(6);
pub(super) const LAUNCH: Duration = Duration::from_secs(20);
const IDLE: Duration = Duration::from_secs(40);
const STALLED: Duration = Duration::from_secs(12);
const READY: u8 = 1;
const BUF: usize = 16 * 1024;

// All reads and writes during setup share a deadline, including fragmented records.
pub(super) struct Wire {
    pub socket: TcpStream,
    pub bytes: super::TransportBytes,
    deadline: Option<Instant>,
}
impl Wire {
    pub fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nodelay(true)?;
        socket.set_nonblocking(false)?;
        Ok(Self {
            socket,
            bytes: super::TransportBytes::default(),
            deadline: Some(Instant::now() + HANDSHAKE),
        })
    }
    pub fn wait(&mut self, budget: Duration) {
        self.deadline = Some(Instant::now() + budget);
    }
    fn remaining(&self) -> io::Result<Option<Duration>> {
        self.deadline
            .map(|end| {
                end.checked_duration_since(Instant::now())
                    .filter(|d| !d.is_zero())
                    .ok_or(ErrorKind::TimedOut.into())
            })
            .transpose()
    }
    fn begin(&mut self) -> io::Result<()> {
        self.deadline = None;
        self.socket.set_read_timeout(None)?;
        self.socket.set_write_timeout(None)?;
        self.socket.set_nonblocking(true)
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(time) = self.remaining()? {
            self.socket.set_read_timeout(Some(time))?
        }
        let n = self.socket.read(buf)?;
        self.bytes.received = self.bytes.received.saturating_add(n as u64);
        Ok(n)
    }
}
impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(time) = self.remaining()? {
            self.socket.set_write_timeout(Some(time))?
        }
        let n = self.socket.write(buf)?;
        self.bytes.sent = self.bytes.sent.saturating_add(n as u64);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

pub(super) type Inbox = StreamOwned<ServerConnection, Wire>;
pub(super) type Hop = StreamOwned<ClientConnection, Wire>;
pub(super) enum Route {
    Direct(Wire),
    Via(Box<Hop>),
}
impl Route {
    pub(super) fn wire(&mut self) -> &mut Wire {
        match self {
            Self::Direct(raw) => raw,
            Self::Via(tls) => &mut tls.sock,
        }
    }
    fn io(&mut self) -> &mut dyn Duplex {
        match self {
            Self::Direct(raw) => raw,
            Self::Via(tls) => tls.as_mut(),
        }
    }
}
trait Duplex: Read + Write {}
impl<T: Read + Write> Duplex for T {}
impl Read for Route {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.io().read(buf)
    }
}
impl Write for Route {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.io().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.io().flush()
    }
}

pub(super) fn accept<S: Read + Write>(
    id: &Identity,
    mut socket: S,
    target: usize,
    slot: Option<u8>,
) -> io::Result<(StreamOwned<ServerConnection, S>, usize, u8)> {
    let config = id
        .server
        .clone()
        .ok_or_else(|| invalid("This role cannot listen"))?;
    let mut session = ServerConnection::new(config).map_err(invalid)?;
    session.set_buffer_limit(Some(4 * BUF));
    while session.is_handshaking() {
        session.complete_io(&mut socket)?;
    }
    let member = id.peer(session.peer_certificates(), session.alpn_protocol(), target)?;
    let mut stream = StreamOwned::new(session, socket);
    let mut header = [0; 33];
    stream.read_exact(&mut header)?;
    let lane = id.admit(member, header)?;
    if slot.is_some_and(|expected| expected != lane) {
        return Err(invalid("Unexpected room route"));
    }
    Ok((stream, member, lane))
}

pub(super) fn ready(stream: &mut impl Write) -> io::Result<()> {
    stream.write_all(&[READY])?;
    stream.flush()
}

fn dial<S: Read + Write>(
    id: &Identity,
    mut socket: S,
    target: usize,
    lane: u8,
    session_tag: Option<&[u8; 16]>,
) -> io::Result<StreamOwned<ClientConnection, S>> {
    let (config, name) = id.client_config(target)?;
    let mut session = ClientConnection::new(config, name).map_err(invalid)?;
    session.set_buffer_limit(Some(4 * BUF));
    while session.is_handshaking() {
        session.complete_io(&mut socket)?;
    }
    if id.peer(session.peer_certificates(), session.alpn_protocol(), target)? != target {
        return Err(invalid("Wrong host or relay identity"));
    }
    let mut stream = StreamOwned::new(session, socket);
    stream.write_all(&id.hello(lane))?;
    if let Some(tag) = session_tag {
        stream.write_all(tag)?;
    }
    stream.flush()?;
    let mut response = [0];
    stream.read_exact(&mut response)?;
    if response != [READY] {
        return Err(invalid("Room route denied"));
    }
    Ok(stream)
}
pub(super) fn connect(addresses: &[SocketAddr]) -> io::Result<Wire> {
    let end = Instant::now() + HANDSHAKE;
    let mut error = io::Error::from(ErrorKind::TimedOut);
    for (i, address) in addresses.iter().enumerate() {
        let remaining = end.saturating_duration_since(Instant::now());
        let share = remaining / (addresses.len() - i) as u32;
        if share.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(address, share) {
            Ok(socket) => return Wire::new(socket),
            Err(e) => error = e,
        }
    }
    Err(error)
}
pub(super) fn register(
    id: &Identity,
    addresses: &[SocketAddr],
    lane: u8,
    session: &[u8; 16],
) -> io::Result<Hop> {
    dial(id, connect(addresses)?, RELAY, lane, Some(session))
}
pub(super) fn paired(mut tls: Hop, budget: Duration) -> io::Result<Route> {
    tls.sock.wait(budget);
    let mut paired = [0];
    tls.read_exact(&mut paired)?;
    if paired != [READY] {
        return Err(invalid("The other side of this room is unavailable"));
    }
    tls.sock.wait(HANDSHAKE);
    Ok(Route::Via(Box::new(tls)))
}
pub(super) type Remote = StreamOwned<ClientConnection, Route>;

// Complete remote authentication before starting the local player's short
// game handshake. A bounded wait protects the host if the player never opens.
pub(super) fn prepare(
    id: &Identity,
    addresses: &[SocketAddr],
    relayed: bool,
) -> io::Result<Remote> {
    let lane = id.route()?;
    let route = if relayed {
        paired(
            dial(id, connect(addresses)?, RELAY, lane, None)?,
            Duration::from_secs(4),
        )?
    } else {
        Route::Direct(connect(addresses)?)
    };
    dial(id, route, HOST, lane, None)
}

pub(super) fn start(guest: &mut StreamOwned<ServerConnection, Route>) -> io::Result<()> {
    ready(guest)?;
    guest.sock.wire().wait(LAUNCH + HANDSHAKE);
    let mut byte = [0];
    guest.read_exact(&mut byte)?;
    if byte != [READY] {
        return Err(invalid("Unexpected player start"));
    }
    Ok(())
}

pub(super) fn close(mut server: Remote) {
    if server.sock.wire().begin().is_ok() {
        server.conn.send_close_notify();
        let _ = server.flush();
    }
}

pub(super) fn join(mut server: Remote, local: TcpStream) -> io::Result<()> {
    server.sock.wire().wait(HANDSHAKE);
    ready(&mut server)?;
    server.sock.wire().begin()?;
    bridge(server, local)
}
pub(super) fn play(
    mut guest: StreamOwned<ServerConnection, Route>,
    local: TcpStream,
) -> io::Result<()> {
    guest.sock.wire().begin()?;
    bridge(guest, local)
}
fn bridge(secure: impl Side, local: TcpStream) -> io::Result<()> {
    local.set_nodelay(true)?;
    local.set_nonblocking(true)?;
    pump(secure, Local(local), || false)
}

pub(super) fn pair(
    mut host: Inbox,
    mut player: Inbox,
    displaced: impl Fn() -> bool,
) -> io::Result<()> {
    for side in [&mut host, &mut player] {
        side.sock.wait(HANDSHAKE);
        side.write_all(&[READY])?;
        side.flush()?;
        side.sock.begin()?;
    }
    pump(host, player, displaced)
}

trait Side: Read + Write {
    fn close(&mut self);
}

// A game that closes with unread news resets this connection. That is its
// normal end, and what is still on the way to it has no reader.
struct Local(TcpStream);
impl Local {
    fn ended(err: &io::Error) -> bool {
        matches!(
            err.kind(),
            ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe
        )
    }
}
impl Read for Local {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf) {
            Err(e) if Self::ended(&e) => Ok(0),
            result => result,
        }
    }
}
impl Write for Local {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.0.write(buf) {
            Err(e) if Self::ended(&e) => Ok(buf.len()),
            result => result,
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
impl Side for Local {
    fn close(&mut self) {}
}
impl<T: Read + Write> Side for StreamOwned<ClientConnection, T> {
    fn close(&mut self) {
        self.conn.send_close_notify()
    }
}
impl<T: Read + Write> Side for StreamOwned<ServerConnection, T> {
    fn close(&mut self) {
        self.conn.send_close_notify()
    }
}

fn pending(err: &io::Error) -> bool {
    matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}
struct Flow {
    bytes: [u8; BUF],
    from: usize,
    to: usize,
    blocked: Option<Instant>,
    eof: bool,
}
impl Flow {
    fn new() -> Self {
        Self {
            bytes: [0; BUF],
            from: 0,
            to: 0,
            blocked: None,
            eof: false,
        }
    }
    fn step(&mut self, input: &mut impl Side, output: &mut impl Side) -> io::Result<bool> {
        let mut progress = false;
        if self.from == self.to && self.blocked.is_none() && !self.eof {
            match input.read(&mut self.bytes) {
                Ok(0) => {
                    self.eof = true;
                    output.close();
                }
                Ok(n) => {
                    self.from = 0;
                    self.to = n;
                    progress = true;
                }
                Err(e) if pending(&e) => return Ok(false),
                Err(e) => return Err(e),
            }
        }
        if self.from < self.to {
            match output.write(&self.bytes[self.from..self.to]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.from += n;
                    progress = true;
                }
                Err(e) if pending(&e) => {}
                Err(e) => return Err(e),
            }
        }
        match output.flush() {
            Ok(()) if self.from == self.to => self.blocked = None,
            Err(e) if !pending(&e) => return Err(e),
            _ => {
                if self.blocked.get_or_insert_with(Instant::now).elapsed() > STALLED {
                    return Err(ErrorKind::TimedOut.into());
                }
            }
        }
        Ok(progress)
    }
    fn done(&self) -> bool {
        self.eof && self.blocked.is_none()
    }
}

// Do not read more plaintext while the previous record is backed up. Both game
// protocols close only after their last response, without a TCP half-close.
fn pump(mut a: impl Side, mut b: impl Side, displaced: impl Fn() -> bool) -> io::Result<()> {
    let (mut ab, mut ba) = (Flow::new(), Flow::new());
    let mut idle = Instant::now();
    loop {
        if displaced() {
            return Err(invalid("Relay seat reclaimed by a new session"));
        }
        let sent = ab.step(&mut a, &mut b)?;
        let received = ba.step(&mut b, &mut a)?;
        if ab.done() || ba.done() {
            return Ok(());
        }
        if sent || received {
            idle = Instant::now();
        } else if idle.elapsed() > IDLE {
            return Err(ErrorKind::TimedOut.into());
        } else {
            thread::sleep(Duration::from_millis(1))
        }
    }
}
