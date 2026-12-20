use super::*;
use std::thread;

pub struct Client {
    port: u16,
    slot: usize,
    timeline: Timeline,
    stream: Option<TcpStream>,
    binding: u32,
    first: bool,
    traffic: Traffic,
}

impl Client {
    pub fn connect(timeline: Timeline, port: u16, slot: u8) -> io::Result<Self> {
        if port == 0 || usize::from(slot) >= PLAYERS || timeline.complete() {
            return Err(invalid("Expected a valid port and player slot"));
        }
        let mut client = Self {
            port,
            slot: slot as usize,
            timeline,
            stream: None,
            binding: 0,
            first: true,
            traffic: Traffic::default(),
        };
        client.reconnect()?;
        Ok(client)
    }
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }
    pub fn traffic(&self) -> Traffic {
        self.traffic
    }
    pub fn binding(&self) -> u32 {
        self.binding
    }
    fn reconnect(&mut self) -> io::Result<()> {
        self.stream = None;
        let now = Instant::now();
        let script = self.timeline.hunt().script();
        let mut available = self.timeline.boundary();
        for e in &script.offline {
            if e.slot as usize == self.slot && (e.tick..e.tick + e.ticks).contains(&available) {
                available = e.tick + e.ticks;
            }
        }
        if available >= script.ticks {
            return Err(invalid("Seat cannot return before the final tick"));
        }
        let limit = join_budget(self.binding == 0)
            + Duration::from_secs(u64::from(available - self.timeline.boundary()).div_ceil(60));
        let mut stream = loop {
            let mut stream = TcpStream::connect_timeout(&address(self.port).into(), TIMEOUT)?;
            configure(&stream)?;
            stream.set_read_timeout(Some(
                limit
                    .saturating_sub(now.elapsed())
                    .max(Duration::from_millis(1)),
            ))?;
            stream.write_all(&hello(&self.timeline, self.slot as u8))?;
            self.traffic.sent += HELLO as u64;
            let status = take::<1>(&mut stream)?[0];
            self.traffic.received += 1;
            match status {
                OK => break stream,
                BUSY if now.elapsed() < limit => {
                    self.traffic.declined += 1;
                    thread::sleep(Duration::from_millis(24))
                }
                _ => return Err(invalid("Seat, script or prefix rejected")),
            }
        };
        stream.set_read_timeout(Some(TIMEOUT))?;
        let data = take::<40>(&mut stream)?;
        let binding = u32::from_le_bytes(data[..4].try_into().unwrap());
        let end = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if binding <= self.binding
            || end < self.timeline.boundary()
            || end >= self.timeline.hunt().script().ticks
        {
            return Err(invalid("Invalid resumption header"));
        }
        let count = end - self.timeline.boundary();
        let mut missed = vec![0; count as usize * 4];
        stream.read_exact(&mut missed)?;
        for row in missed.as_chunks::<4>().0 {
            self.timeline.commit(decode_turn(*row)?)?;
        }
        if data[8..] != self.timeline.fingerprint() {
            return Err(invalid("Wrong resumption transcript"));
        }
        self.traffic.received += 40 + u64::from(count) * 4;
        self.traffic.catchup_ticks += u64::from(count);
        self.traffic.accepted += 1;
        // Other invited players may still be in the two-minute lobby.
        stream.set_read_timeout(Some(RECEIVE_BUDGET + LOBBY_BUDGET))?;
        self.first = true;
        self.stream = Some(stream);
        self.binding = binding;
        Ok(())
    }
    pub fn advance(&mut self, input: Option<Command>) -> io::Result<()> {
        if self.timeline.complete() {
            return Err(invalid("Past final tick"));
        }
        if !self.timeline.hunt().scripted().online[self.slot] {
            self.traffic.lost += 1;
            self.reconnect()?;
        }
        let command = input.unwrap_or_else(|| self.timeline.hunt().scripted().commands[self.slot]);
        let tick = self.timeline.boundary();
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| invalid("No active stream"))?;
        stream.write_all(&encode_input(self.binding, tick, command)?)?;
        self.traffic.sent += 9;
        let data = take::<8>(stream)?;
        if self.first {
            self.first = false;
            stream.set_read_timeout(Some(RECEIVE_BUDGET))?;
        }
        self.traffic.received += 8;
        if data[..4] != tick.to_le_bytes() {
            return Err(invalid("Unexpected turn"));
        }
        let orders = decode_turn(data[4..].try_into().unwrap())?;
        if !orders.online[self.slot] || orders.commands[self.slot] != command {
            return Err(invalid("Host did not commit the requested input"));
        }
        self.timeline.commit(orders)?;
        if checkpoint(&self.timeline) {
            if take::<32>(stream)? != self.timeline.fingerprint() {
                return Err(invalid("Divergent turn"));
            }
            self.traffic.received += 32;
        }
        if self.timeline.complete() {
            stream.write_all(&self.timeline.fingerprint())?;
            self.traffic.sent += 32;
            self.traffic.receipts += 1;
        }
        Ok(())
    }
}

fn join_budget(initial: bool) -> Duration {
    if initial {
        LOBBY_BUDGET + TIMEOUT
    } else {
        TIMEOUT
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initially_offline_seat_can_wait_through_the_lobby() {
        assert_eq!(join_budget(true) - join_budget(false), LOBBY_BUDGET);
        assert!(join_budget(true) > Duration::from_secs(120));
        let longest = TURN_BUDGET + Duration::from_millis(crate::hunt::MAX_TICKS as u64);
        assert!(RECEIVE_BUDGET > longest + TIMEOUT);
    }
}
