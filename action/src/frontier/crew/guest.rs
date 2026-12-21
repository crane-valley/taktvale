use super::*;

pub struct Guest {
    log: Log,
    stream: TcpStream,
    binding: u32,
    slot: usize,
    traffic: Traffic,
    first: bool,
}
impl Guest {
    pub fn connect(mut log: Log, port: u16, slot: u8) -> io::Result<Self> {
        if log.stored() {
            return Err(invalid("Only the host may open the expedition directory"));
        }
        if log.done() || port == 0 || slot >= 4 {
            return Err(invalid("Expected valid port, seat and active mission"));
        }
        let mut stream = TcpStream::connect_timeout(&address(port).into(), TIMEOUT)?;
        configure(&stream)?;
        stream.write_all(&log.hello(slot))?;
        if take::<1>(&mut stream)? != [READY] {
            return Err(invalid("Expedition seat, mission or history rejected"));
        }
        let header = take::<40>(&mut stream)?;
        let binding = u32::from_le_bytes(header[..4].try_into().unwrap());
        let to = u32::from_le_bytes(header[4..8].try_into().unwrap());
        if binding == 0 || to < log.boundary() || to >= log.game().mission().ticks {
            return Err(invalid("Invalid expedition resume header"));
        }
        let missing = to - log.boundary();
        let mut rows = vec![[0u8; 4]; missing as usize];
        stream.read_exact(rows.as_flattened_mut())?;
        for row in rows {
            log.commit(Turn::decode(row)?)?;
        }
        if log.done() || log.stamp() != header[8..] {
            return Err(invalid("Expedition state mismatch on join"));
        }
        stream.set_read_timeout(Some(LOBBY_BUDGET + SETTLE + TIMEOUT * 2))?;
        let traffic = Traffic {
            joined: 1,
            sent: HELLO as u64,
            received: ACCEPT as u64 + 4 * u64::from(missing),
            catchup: missing.into(),
            ..Default::default()
        };
        Ok(Self {
            log,
            stream,
            binding,
            slot: slot as usize,
            traffic,
            first: true,
        })
    }
    pub fn log(&self) -> &Log {
        &self.log
    }
    pub fn binding(&self) -> u32 {
        self.binding
    }
    pub fn traffic(&self) -> Traffic {
        self.traffic
    }
    pub fn advance(&mut self, local: Option<Input>) -> io::Result<Turn> {
        if self.log.done() {
            return Err(invalid("Expedition complete"));
        }
        let input = local.unwrap_or_else(|| self.log.game().scripted()[self.slot]);
        let tick = self.log.boundary();
        self.stream
            .write_all(&submission(self.binding, tick, input)?)?;
        self.traffic.sent += 9;
        let data = take::<8>(&mut self.stream)?;
        self.traffic.received += 8;
        if self.first {
            self.first = false;
            self.stream
                .set_read_timeout(Some(SETTLE + TIMEOUT * 2 + TURN_BUDGET))?;
        }
        let turn = Turn::decode(data[4..].try_into().unwrap())?;
        if data[..4] != tick.to_le_bytes()
            || turn.players & (1 << self.slot) == 0
            || turn.commands[self.slot] != input
        {
            return Err(invalid("Host did not commit this turn and command"));
        }
        self.log.commit(turn)?;
        if self.log.checkpoint() {
            let stamp = self.log.stamp();
            if take::<32>(&mut self.stream)? != stamp {
                return Err(invalid("Expedition replay diverged"));
            }
            self.traffic.received += 32;
            if self.log.done() {
                self.stream.write_all(&stamp)?;
                self.traffic.sent += 32;
                self.traffic.receipts += 1;
            }
        }
        Ok(turn)
    }
}
