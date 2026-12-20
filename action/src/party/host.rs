use super::*;
use std::thread;

struct Link {
    stream: TcpStream,
    binding: u32,
    replay_time: Duration,
}

impl Link {
    fn input_before(&mut self, tick: u32, end: Instant) -> io::Result<Command> {
        let mut packet = [0; 9];
        let mut read = 0;
        let mut queued_only = false;
        while read < packet.len() {
            // All seats share one deadline. Later seats can still have a complete
            // input in their socket buffers after a silent peer exhausted it.
            if let Some(left) = end
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
            {
                self.stream.set_read_timeout(Some(left))?;
            } else if !queued_only {
                self.stream.set_nonblocking(true)?;
                queued_only = true;
            }
            match self.stream.read(&mut packet[read..]) {
                Ok(0) => return Err(invalid("Guest closed before submitting a turn")),
                Ok(n) => read += n,
                Err(e) if e.kind() == ErrorKind::Interrupted && !queued_only => continue,
                Err(e) => return Err(e),
            }
        }
        if queued_only {
            self.stream.set_nonblocking(false)?
        }
        decode_input(packet, self.binding, tick)
    }
}

pub struct Host {
    timeline: Timeline,
    listener: TcpListener,
    invited: u8,
    strict: bool,
    links: [Option<Link>; PLAYERS],
    generations: [u32; PLAYERS],
    traffic: Traffic,
    awaiting_departure: u8,
}

impl Host {
    pub fn bind(timeline: Timeline, port: u16, invited: u8, strict: bool) -> io::Result<Self> {
        if invited == 0 || invited > 15 || timeline.complete() {
            return Err(invalid("Expected active party and invited slots"));
        }
        let listener = TcpListener::bind(address(port))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            timeline,
            listener,
            invited,
            strict,
            links: std::array::from_fn(|_| None),
            generations: [0; PLAYERS],
            traffic: Traffic::default(),
            awaiting_departure: 0,
        })
    }
    pub fn port(&self) -> io::Result<u16> {
        Ok(self.listener.local_addr()?.port())
    }
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }
    pub fn traffic(&self) -> Traffic {
        self.traffic
    }
    pub fn connected(&self) -> u8 {
        self.links
            .iter()
            .enumerate()
            .fold(0, |v, (i, x)| v | (u8::from(x.is_some()) << i))
    }
    fn required(&self, orders: &Orders) -> u8 {
        let mut mask = self.invited;
        for i in 0..PLAYERS {
            if !orders.online[i] {
                mask &= !(1 << i)
            }
        }
        mask & !self.awaiting_departure
    }

    fn register(&mut self, mut stream: TcpStream, mask: u8) -> io::Result<bool> {
        configure(&stream)?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        let msg = take::<HELLO>(&mut stream)?;
        self.traffic.received += HELLO as u64;
        let i = msg[4] as usize;
        let from = u32::from_le_bytes(msg[37..41].try_into().unwrap());
        let rows = self.timeline.suffix(from, &msg[41..]);
        let result = if &msg[..4] != PROTOCOL
            || i >= PLAYERS
            || self.invited & (1 << i) == 0
            || msg[5..37] != self.timeline.id
            || rows.is_none()
            || self.links[i].is_some()
        {
            REJECT
        } else if mask & (1 << i) == 0 {
            BUSY
        } else {
            OK
        };
        if result != OK {
            stream.write_all(&[result])?;
            self.traffic.sent += 1;
            return Ok(false);
        }
        stream.set_read_timeout(Some(TIMEOUT))?;
        let binding = self.generations[i]
            .checked_add(1)
            .ok_or_else(|| invalid("Too many connections"))?;
        let mut response = [0; ACCEPT];
        response[0] = OK;
        response[1..5].copy_from_slice(&binding.to_le_bytes());
        response[5..9].copy_from_slice(&self.timeline.boundary().to_le_bytes());
        response[9..].copy_from_slice(&self.timeline.fingerprint());
        let rows = rows.unwrap();
        stream.write_all(&response)?;
        stream.write_all(rows)?;
        self.traffic.sent += (ACCEPT + rows.len()) as u64;
        self.traffic.accepted += 1;
        self.traffic.catchup_ticks += (rows.len() / 4) as u64;
        self.generations[i] = binding;
        self.links[i] = Some(Link {
            stream,
            binding,
            replay_time: Duration::from_millis((rows.len() / 4) as u64),
        });
        Ok(true)
    }
    fn poll(&mut self, mask: u8) -> io::Result<()> {
        for _ in 0..PLAYERS {
            match self.listener.accept() {
                Ok((stream, addr)) => {
                    if !addr.ip().is_loopback() || !self.register(stream, mask).unwrap_or(false) {
                        self.traffic.declined += 1;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    fn gather(&mut self, mask: u8, timeout: Duration) -> io::Result<()> {
        let start = Instant::now();
        while mask & !self.connected() != 0 {
            self.poll(mask)?;
            if mask & !self.connected() == 0 {
                break;
            }
            if start.elapsed() > timeout {
                return Err(io::Error::new(
                    ErrorKind::TimedOut,
                    "Invited seats did not connect",
                ));
            }
            thread::sleep(Duration::from_millis(2))
        }
        Ok(())
    }
    pub fn wait_for_players(&mut self, timeout: Duration) -> io::Result<()> {
        self.gather(self.required(&self.timeline.hunt().scripted()), timeout)
    }
    fn disconnect(&mut self, i: usize) {
        self.traffic.lost += 1;
        self.links[i] = None;
    }
    fn collect(&mut self, orders: &mut Orders, tick: u32) -> io::Result<()> {
        let allowance = self
            .links
            .iter_mut()
            .flatten()
            .map(|link| std::mem::take(&mut link.replay_time))
            .max()
            .unwrap_or_default();
        let end = Instant::now() + TURN_BUDGET + allowance;
        for i in 0..PLAYERS {
            if self.invited & (1 << i) == 0 {
                continue;
            }
            let mut input = None;
            if let Some(link) = &mut self.links[i] {
                match link.input_before(tick, end) {
                    Ok(c) => {
                        input = Some(c);
                        self.traffic.received += 9;
                    }
                    Err(e) if self.strict => return Err(e),
                    Err(_) => self.disconnect(i),
                }
            }
            orders.online[i] = input.is_some();
            orders.commands[i] = input.unwrap_or_default();
        }
        Ok(())
    }
    pub fn advance(&mut self, local: Option<Command>) -> io::Result<()> {
        let tick = self.timeline.boundary();
        if self.timeline.complete() {
            return Err(invalid("Past final tick"));
        }
        let mut orders = self.timeline.hunt().scripted();
        if let Some(c) = local {
            if self.invited & 1 != 0 {
                return Err(invalid("Slot zero reserved for remote player"));
            }
            encode_command(c)?;
            if orders.online[0] {
                orders.commands[0] = c
            }
        }
        let mask = self.required(&orders);
        self.awaiting_departure = 0;
        for i in 0..PLAYERS {
            if mask & (1 << i) == 0 && self.links[i].is_some() {
                self.disconnect(i)
            }
        }
        if self.strict {
            self.gather(mask, TIMEOUT)?;
        } else if mask & !self.connected() != 0 {
            self.poll(mask)?;
        }
        self.collect(&mut orders, tick)?;
        let turn = self.timeline.commit(orders)?;
        let mut packet = [0; 40];
        packet[..4].copy_from_slice(&tick.to_le_bytes());
        packet[4..8].copy_from_slice(&turn);
        let len = if checkpoint(&self.timeline) {
            packet[8..].copy_from_slice(&self.timeline.fingerprint());
            40
        } else {
            8
        };
        for i in 0..PLAYERS {
            let Some(link) = &mut self.links[i] else {
                continue;
            };
            if let Err(e) = link.stream.write_all(&packet[..len]) {
                if self.strict {
                    return Err(e);
                }
                // The failed write happened after an online commit. Publish a departure
                // before a replacement can acquire this slot.
                self.awaiting_departure |= 1 << i;
                self.disconnect(i);
            } else {
                self.traffic.sent += len as u64;
            }
        }
        if self.timeline.complete() {
            for link in self.links.iter_mut().flatten() {
                link.stream.set_read_timeout(Some(TIMEOUT))?;
                if take::<32>(&mut link.stream)? != self.timeline.fingerprint() {
                    return Err(invalid("Client transcript diverged"));
                }
                self.traffic.received += 32;
                self.traffic.receipts += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
