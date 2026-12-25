use super::*;
use crate::admission::{Admission, Permit};
use std::thread;

const PENDING: usize = 8;
struct Greeting {
    assigned: Option<Permit>,
    stream: TcpStream,
    opened: Instant,
    bytes: [u8; HELLO],
    used: usize,
}
impl Greeting {
    fn read(&mut self) -> io::Result<bool> {
        if self.opened.elapsed() >= TURN_BUDGET {
            return Err(invalid("Greeting expired"));
        }
        match self.stream.read(&mut self.bytes[self.used..]) {
            Ok(0) => Err(invalid("Incomplete greeting")),
            Ok(n) => {
                self.used += n;
                Ok(self.used == HELLO)
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }
}

struct Link {
    assigned: Option<Permit>,
    stream: TcpStream,
    binding: u32,
    allowance: Duration,
    buffered: bool,
}

pub struct Host {
    log: Log,
    listener: Admission,
    invited: u8,
    held: [Option<Link>; 4],
    generation: [u32; 4],
    queue: Vec<Greeting>,
    traffic: Traffic,
}
impl Host {
    pub fn bind(log: Log, port: u16, seats: u8, player: bool) -> io::Result<Self> {
        let listener = TcpListener::bind(address(port))?;
        listener.set_nonblocking(true)?;
        Self::serve(log, seats, player, Admission::Local(listener))
    }
    pub(crate) fn serve(
        log: Log,
        seats: u8,
        player: bool,
        listener: Admission,
    ) -> io::Result<Self> {
        log.require_turn()?;
        if !(2..=4).contains(&seats) || log.done() {
            return Err(invalid(
                "Expected an unfinished expedition and 2 to 4 seats",
            ));
        }
        let invited = ((1 << seats) - 1) & !u8::from(player);
        Ok(Self {
            log,
            listener,
            invited,
            held: std::array::from_fn(|_| None),
            generation: [0; 4],
            queue: Vec::new(),
            traffic: Traffic::default(),
        })
    }
    pub fn log(&self) -> &Log {
        &self.log
    }
    pub fn port(&self) -> io::Result<u16> {
        Ok(self.listener.local_addr()?.port())
    }
    pub fn traffic(&self) -> Traffic {
        self.traffic
    }
    pub fn invited(&self) -> u8 {
        self.invited
    }
    pub fn connected(&self) -> u8 {
        self.held
            .iter()
            .enumerate()
            .fold(0, |m, (i, p)| m | (u8::from(p.is_some()) << i))
    }
    pub fn ready(&self) -> bool {
        self.connected() == self.invited
    }

    fn welcome(&mut self, g: Greeting) -> io::Result<()> {
        let Greeting {
            mut stream,
            bytes,
            assigned,
            ..
        } = g;
        configure(&stream)?;
        self.traffic.received += HELLO as u64;
        let seat = bytes[4] as usize;
        let from = u32::from_le_bytes(bytes[37..41].try_into().unwrap());
        let buffered = &bytes[..4] == BUFFERED && assigned.is_some();
        if (!buffered && &bytes[..4] != MAGIC)
            || seat >= 4
            || assigned
                .as_ref()
                .is_some_and(|id| id.closed() || usize::from(id.seat) != seat + 1)
            || self.invited & (1 << seat) == 0
            || self.held[seat].is_some()
            || bytes[5..37] != self.log.id
            || self.log.prefix(from).is_none_or(|h| h != bytes[41..])
        {
            stream.write_all(&[REFUSED])?;
            self.traffic.sent += 1;
            return Err(invalid("Seat, mission or history rejected"));
        }
        let binding = self.generation[seat]
            .checked_add(1)
            .ok_or_else(|| invalid("Seat generation exceeded"))?;
        let mut reply = [0; ACCEPT];
        reply[0] = if assigned.is_some() { ROOM } else { READY };
        reply[1..5].copy_from_slice(&binding.to_le_bytes());
        reply[5..9].copy_from_slice(&self.log.boundary().to_le_bytes());
        reply[9..].copy_from_slice(&self.log.stamp());
        stream.write_all(&reply)?;
        let suffix = &self.log.rows[from as usize..];
        stream.write_all(suffix.as_flattened())?;
        self.traffic.sent += (ACCEPT + 4 * suffix.len()) as u64;
        self.traffic.catchup += suffix.len() as u64;
        self.traffic.joined += 1;
        self.generation[seat] = binding;
        self.held[seat] = Some(Link {
            assigned,
            stream,
            binding,
            allowance: Duration::from_millis(suffix.len() as u64),
            buffered,
        });
        Ok(())
    }
    pub fn poll(&mut self) -> io::Result<()> {
        self.log.require_turn()?;
        if self.log.done() {
            return Err(invalid("Expedition ended"));
        }
        // A departed player may have left a whole first turn in the socket.
        // Free that lobby seat without consuming input from a live player.
        for i in 0..self.held.len() {
            if self.held[i]
                .as_ref()
                .and_then(|peer| peer.assigned.as_ref())
                .is_some_and(Permit::closed)
            {
                self.lose(i);
            }
        }
        for _ in self.queue.len()..PENDING {
            match self.listener.accept() {
                Ok((stream, assigned)) => {
                    stream.set_nonblocking(true)?;
                    self.queue.push(Greeting {
                        assigned,
                        stream,
                        opened: Instant::now(),
                        bytes: [0; HELLO],
                        used: 0,
                    });
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::ConnectionAborted => {
                    self.traffic.rejected += 1;
                }
                Err(e) => return Err(e),
            }
        }
        let mut i = 0;
        while i < self.queue.len() {
            match self.queue[i].read() {
                Ok(false) => i += 1,
                result => {
                    let g = self.queue.remove(i);
                    if result.is_err() || self.welcome(g).is_err() {
                        self.traffic.rejected += 1;
                    }
                }
            }
        }
        Ok(())
    }
    pub fn wait(&mut self, budget: Duration) -> io::Result<()> {
        let start = Instant::now();
        while !self.ready() {
            self.poll()?;
            if self.ready() {
                break;
            }
            if start.elapsed() >= budget {
                return Err(io::Error::new(
                    ErrorKind::TimedOut,
                    "Waiting for expedition seats",
                ));
            }
            thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }
    fn lose(&mut self, i: usize) {
        self.traffic.lost += 1;
        self.held[i] = None;
    }
    fn gather(&mut self, commands: &mut Commands, tick: u32) {
        let extra = self
            .held
            .iter_mut()
            .flatten()
            .map(|p| std::mem::take(&mut p.allowance))
            .max()
            .unwrap_or_default();
        let end = Instant::now() + TURN_BUDGET + extra;
        for (i, c) in commands.iter_mut().enumerate() {
            if self.invited & (1 << i) == 0 {
                continue;
            }
            if let Some(link) = &mut self.held[i] {
                let result = read_before::<9>(&mut link.stream, end).and_then(|mut b| {
                    if link.buffered && b[8] == GUIDED {
                        b[8] = c.code().map_err(invalid)?;
                    }
                    admit(link.binding, tick, b)
                });
                match result {
                    Ok(input) => {
                        *c = input;
                        self.traffic.received += 9;
                        continue;
                    }
                    Err(_) => self.lose(i),
                }
            }
            self.traffic.fallback[i] += 1;
        }
    }
    // An ordinary turn reads one submission. At a pause we must also read
    // the queued future commands before closing, or TCP can reset the link.
    fn discard_pending(&mut self, include_current: bool) {
        let end = Instant::now() + TIMEOUT;
        let left = self.log.game().mission().ticks - self.log.boundary();
        for i in 0..4 {
            if let Some(link) = &mut self.held[i] {
                let count =
                    left.min(u32::from(include_current) + if link.buffered { LEAD } else { 0 });
                if (0..count).all(|_| read_before::<9>(&mut link.stream, end).is_ok()) {
                    self.traffic.received += 9 * u64::from(count);
                } else {
                    self.lose(i);
                }
            }
        }
    }

    fn send(&mut self, packet: &[u8], receipt: bool) {
        for i in 0..4 {
            if let Some(link) = &mut self.held[i] {
                if link.stream.write_all(packet).is_err() {
                    self.lose(i);
                } else {
                    self.traffic.sent += packet.len() as u64;
                }
            }
        }
        if receipt {
            let end = Instant::now() + TIMEOUT;
            for i in 0..4 {
                if let Some(link) = &mut self.held[i] {
                    if read_before::<32>(&mut link.stream, end).is_ok_and(|ack| ack == packet[8..])
                    {
                        self.traffic.received += 32;
                        self.traffic.receipts += 1;
                    } else {
                        self.lose(i);
                    }
                }
            }
        }
    }

    #[cfg(feature = "online-play")]
    pub(crate) fn pause(&mut self) {
        self.discard_pending(true);
        let mut packet = [0; 40];
        packet[..4].copy_from_slice(&PAUSED.to_le_bytes());
        packet[4..8].copy_from_slice(&self.log.boundary().to_le_bytes());
        packet[8..].copy_from_slice(&self.log.stamp());
        self.send(&packet, true);
    }

    pub fn advance(&mut self, local: Option<Input>) -> io::Result<Turn> {
        self.advance_until(local, None)
    }
    pub(crate) fn advance_until(
        &mut self,
        local: Option<Input>,
        stop: Option<u32>,
    ) -> io::Result<Turn> {
        if self.log.done() {
            return Err(invalid("Expedition complete"));
        }
        let mut commands = self.log.game().scripted();
        let player = self.invited & 1 == 0;
        if let Some(input) = local {
            if !player || !input.valid() {
                return Err(invalid("Invalid host input"));
            }
            commands[0] = input;
        }
        self.poll()?;
        let tick = self.log.boundary();
        self.gather(&mut commands, tick);
        let turn = Turn {
            commands,
            players: self.connected() | u8::from(player),
        };
        let bytes = self.log.commit(turn)?;
        let pause = !self.log.done() && stop == Some(self.log.boundary());
        if self.log.done() || pause {
            self.discard_pending(false);
        }
        let mut packet = [0; 40];
        let reply = if pause { tick | LAST } else { tick };
        packet[..4].copy_from_slice(&reply.to_le_bytes());
        packet[4..8].copy_from_slice(&bytes);
        let len = if self.log.checkpoint() || pause {
            packet[8..].copy_from_slice(&self.log.stamp());
            40
        } else {
            8
        };
        self.send(&packet[..len], self.log.done() || pause);
        Ok(turn)
    }
}
