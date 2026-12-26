use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

fn response<const N: usize>(
    stream: &mut TcpStream,
    stop: Option<&AtomicBool>,
    budget: Duration,
) -> io::Result<[u8; N]> {
    let Some(stop) = stop else {
        return take(stream);
    };
    // Shutting down a cloned socket need not wake a pending Winsock receive.
    // Keep partial packets intact and spend less time polling a stalled lobby.
    stream.set_nonblocking(true)?;
    let result = (|| {
        let start = Instant::now();
        let mut bytes = [0; N];
        let mut n = 0;
        while n < N {
            if stop.load(Ordering::Acquire) {
                return Err(io::Error::from(ErrorKind::Interrupted));
            }
            let elapsed = start.elapsed();
            if elapsed >= budget {
                return Err(io::Error::from(ErrorKind::TimedOut));
            }
            match stream.read(&mut bytes[n..]) {
                Ok(0) => return Err(io::Error::from(ErrorKind::UnexpectedEof)),
                Ok(count) => n += count,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    let ms = if elapsed < Duration::from_millis(40) {
                        2
                    } else {
                        25
                    };
                    std::thread::sleep(Duration::from_millis(ms).min(budget - elapsed));
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(bytes)
    })();
    stream.set_nonblocking(false)?;
    result
}

pub struct Guest {
    log: Log,
    stream: TcpStream,
    binding: u32,
    slot: usize,
    traffic: Traffic,
    first: bool,
    paused: bool,
    room: bool,
    queue: Option<std::collections::VecDeque<Option<Input>>>,
}
impl Guest {
    pub fn connect(log: Log, port: u16, slot: u8) -> io::Result<Self> {
        Self::open(log, port, slot, false)
    }

    /// An authenticated room can keep six turns in flight. The first five
    /// use neutral input for manual control, or the guide for automatic play.
    /// Later calls schedule an input five ticks ahead and verify this tick.
    /// Uncommitted requests are discarded on disconnect or mission end.
    pub fn connect_buffered(log: Log, port: u16, slot: u8) -> io::Result<Self> {
        Self::open(log, port, slot, true)
    }

    fn open(mut log: Log, port: u16, slot: u8, buffered: bool) -> io::Result<Self> {
        if log.stored() {
            return Err(invalid("Only the host may open the expedition directory"));
        }
        if log.done() || port == 0 || slot >= 4 {
            return Err(invalid("Expected valid port, seat and active mission"));
        }
        log.require_turn()?;
        let mut stream = TcpStream::connect_timeout(&address(port).into(), TIMEOUT)?;
        configure(&stream)?;
        let mut hello = log.hello(slot);
        if buffered {
            hello[..4].copy_from_slice(BUFFERED);
        }
        stream.write_all(&hello)?;
        let [accepted] = take::<1>(&mut stream)?;
        let room = accepted == ROOM;
        if !room && (accepted != READY || buffered) {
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
        stream.set_read_timeout(Some(FIRST_REPLY))?;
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
            paused: false,
            room,
            queue: buffered.then(|| std::collections::VecDeque::with_capacity(LEAD as usize + 1)),
        })
    }
    /// The host paused and the local recording matches its final stamp.
    pub fn paused(&self) -> bool {
        self.paused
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
        self.exchange(local, None)
    }

    /// For a window that may close during a pending receive. On interruption,
    /// keep the admitted log and drop this guest before rejoining.
    pub fn advance_cancellable(
        &mut self,
        local: Option<Input>,
        stop: &AtomicBool,
    ) -> io::Result<Turn> {
        self.exchange(local, Some(stop))
    }

    fn submit(&mut self, local: Option<Input>) -> io::Result<Input> {
        let tick = self.log.boundary();
        let Some(queue) = &mut self.queue else {
            let input = local.unwrap_or_else(|| self.log.game().scripted()[self.slot]);
            self.stream
                .write_all(&submission(self.binding, tick, input)?)?;
            self.traffic.sent += SUBMISSION as u64;
            return Ok(input);
        };

        // A future guide action depends on intervening turns. Ask the host
        // to resolve it, and independently compute it once the prefix exists.
        let end = self.log.game().mission().ticks.min(tick + LEAD + 1);
        for at in tick + queue.len() as u32..end {
            let command = if at == tick + LEAD {
                local
            } else {
                local.map(|_| Input::default())
            };
            let packet = match command {
                Some(input) => submission(self.binding, at, input)?,
                None => Submission {
                    binding: self.binding,
                    tick: at,
                    code: GUIDED,
                }
                .encode(),
            };
            self.stream.write_all(&packet)?;
            self.traffic.sent += SUBMISSION as u64;
            queue.push_back(command);
        }
        let expected = queue
            .pop_front()
            .ok_or_else(|| invalid("No scheduled input"))?;
        Ok(expected.unwrap_or_else(|| self.log.game().scripted()[self.slot]))
    }

    fn verify(&mut self, stop: Option<&AtomicBool>, pause: bool) -> io::Result<()> {
        let stamp = self.log.stamp();
        if response::<32>(&mut self.stream, stop, SETTLE + TIMEOUT * 2 + TURN_BUDGET)? != stamp {
            return Err(invalid("Expedition replay diverged"));
        }
        self.traffic.received += 32;
        if self.log.done() || pause {
            self.stream.write_all(&stamp)?;
            self.traffic.sent += 32;
            self.traffic.receipts += 1;
        }
        self.paused = pause;
        Ok(())
    }

    fn exchange(&mut self, local: Option<Input>, stop: Option<&AtomicBool>) -> io::Result<Turn> {
        if self.paused {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        if self.log.done() {
            return Err(invalid("Expedition complete"));
        }
        self.log.require_turn()?;
        let tick = self.log.boundary();
        let input = self.submit(local)?;
        let budget = SETTLE + TIMEOUT * 2;
        let wait = if self.first {
            FIRST_REPLY
        } else {
            budget + TURN_BUDGET
        };
        let data = response::<8>(&mut self.stream, stop, wait)?;
        self.traffic.received += 8;
        if self.first {
            self.first = false;
            self.stream
                .set_read_timeout(Some(SETTLE + TIMEOUT * 2 + TURN_BUDGET))?;
        }
        let reply = u32::from_le_bytes(data[..4].try_into().unwrap());
        if self.room && reply == PAUSED && data[4..] == tick.to_le_bytes() {
            self.verify(stop, true)?;
            return Err(ErrorKind::ConnectionAborted.into());
        }
        let pause = self.room && reply == (tick | LAST);
        let turn = Turn::decode(data[4..].try_into().unwrap())?;
        if reply != tick && !pause
            || turn.players & (1 << self.slot) == 0
            || turn.commands[self.slot] != input
        {
            return Err(invalid("Host did not commit this turn and command"));
        }
        self.log.commit(turn)?;
        if self.log.checkpoint() || pause {
            self.verify(stop, pause)?;
        }
        Ok(turn)
    }
}
