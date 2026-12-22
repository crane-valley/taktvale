//! Independent, trusted local processes share one ordered crossing.
//! No peer supplies world state. Each guest replays the host's row.
use super::{
    Action, Host, Live,
    transport::{configure_peer, receive, submission, update},
};
use crate::party::{LOBBY_BUDGET, TURN_BUDGET, address, invalid, read_before};
use serde_json::{Value, json};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

mod handshake;
#[cfg(test)]
mod tests;

pub use handshake::Lobby;
use handshake::{Roster, Scope};

// The first guest can be waiting while the host collects other receipts,
// paces a turn at 1 Hz, gathers the next row and sends it to every peer.
const RESPONSE_BUDGET: Duration = TURN_BUDGET
    .saturating_mul(3)
    .saturating_add(Duration::from_secs(1));

type Peers = [Option<TcpStream>; 4];

enum Link {
    Host(Peers),
    Guest(TcpStream),
}

/// A session is terminal after a turn error. The accepted prefix remains
/// available for a fresh lobby, even if the last receipt was lost.
pub struct Party<'a> {
    live: Live<'a>,
    link: Link,
    roster: Roster,
    seat: Option<u8>,
    start: u32,
    stop: u32,
    closed: bool,
    receipts: u32,
}

impl<'a> Party<'a> {
    pub fn join(
        port: u16,
        seat: u8,
        live: Live<'a>,
        wait: Duration,
        cancel: &AtomicBool,
    ) -> io::Result<Self> {
        let scope = Scope::new(&live)?;
        let (socket, roster, stop) = scope.connect(port, seat, wait, cancel, live.end())?;
        Ok(Self {
            start: live.tick(),
            stop,
            live,
            roster,
            seat: Some(seat),
            link: Link::Guest(socket),
            closed: false,
            receipts: 0,
        })
    }

    pub fn tick(&self) -> u32 {
        self.live.tick()
    }
    pub fn end(&self) -> u32 {
        self.stop
    }
    pub fn seat(&self) -> Option<u8> {
        self.seat
    }
    pub fn capture(&self) -> io::Result<Value> {
        self.live.capture()
    }

    pub fn report(&self) -> io::Result<Value> {
        let role = match self.link {
            Link::Guest(_) => "guest",
            Link::Host(_) if self.roster.player => "player",
            Link::Host(_) => "dedicated",
        };
        let guests: Vec<_> = (1..=4).filter(|&s| self.roster.invited(s)).collect();
        Ok(
            json!({"version":1,"role":role,"seat":self.seat,"start":self.start,
            "end":self.stop,"guests":guests,"traffic":{"receipts":self.receipts},
            "replay":self.live.summary()?}),
        )
    }

    /// A missing local action follows the guide. Unoccupied seats are also
    /// guided. An explicit wait takes control of just the caller's seat.
    pub fn step(&mut self, action: Option<Action>) -> io::Result<[Action; 4]> {
        if self.closed || self.tick() >= self.stop {
            return Err(invalid("Crossing party stopped"));
        }
        self.closed = true;
        let result = self.exchange(action);
        if result.is_ok() {
            self.closed = false;
        } else {
            self.disconnect();
        }
        result
    }

    fn disconnect(&self) {
        let close = |socket: &TcpStream| {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        };
        match &self.link {
            Link::Host(peers) => peers.iter().flatten().for_each(close),
            Link::Guest(socket) => close(socket),
        }
    }

    fn exchange(&mut self, action: Option<Action>) -> io::Result<[Action; 4]> {
        let tick = self.tick();
        let mut row = self.live.guided()?;
        if let Some(command) = action {
            let seat = self
                .seat
                .ok_or_else(|| invalid("A dedicated host has no local seat"))?;
            row[usize::from(seat - 1)] = command;
        }
        let deadline = Instant::now() + TURN_BUDGET;
        match &mut self.link {
            Link::Host(peers) => {
                let mut slots = [None; 4];
                for (i, peer) in peers.iter_mut().enumerate() {
                    if let Some(s) = peer {
                        receive(&mut slots, tick, i, read_before(s, deadline)?)?;
                        row[i] = Action::decode(
                            slots[i].ok_or_else(|| invalid("Missing crossing action"))?,
                        )?;
                    }
                }
                // The host owns this row before any write. A dropped peer
                // cannot make a completed purchase safe to apply twice.
                let digest = self.live.party_turn(row, None)?;
                let packet = update(tick, row.map(|a| a as u8), digest);
                let deadline = Instant::now() + TURN_BUDGET;
                for s in peers.iter_mut().flatten() {
                    send(s, &packet, deadline)?;
                }
                let ack = receipt(tick, digest);
                for s in peers.iter_mut().flatten() {
                    if read_before(s, deadline)? != ack {
                        return Err(invalid("Unexpected crossing receipt"));
                    }
                    self.receipts += 1;
                }
            }
            Link::Guest(socket) => {
                let index = usize::from(self.seat.expect("Guest owns one seat") - 1);
                let chosen = row[index] as u8;
                send(socket, &submission(tick, index, chosen), deadline)?;
                let packet = read_before::<40>(socket, Instant::now() + RESPONSE_BUDGET)?;
                if packet[..4] != tick.to_le_bytes() || packet[4 + index] != chosen {
                    return Err(invalid("Host changed crossing input or tick"));
                }
                for (dst, &code) in row.iter_mut().zip(&packet[4..8]) {
                    *dst = Action::decode(code)?;
                }
                let digest = packet[8..].try_into().expect("Fixed size trace field");
                self.live.party_turn(row, Some(digest))?;
                send(socket, &receipt(tick, digest), Instant::now() + TURN_BUDGET)?;
                self.receipts += 1;
            }
        }
        Ok(row)
    }
}

fn receipt(tick: u32, digest: [u8; 32]) -> [u8; 36] {
    let mut bytes = [0; 36];
    bytes[..4].copy_from_slice(&tick.to_le_bytes());
    bytes[4..].copy_from_slice(&digest);
    bytes
}

fn remaining(end: Instant) -> io::Result<Duration> {
    end.checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::Error::new(ErrorKind::TimedOut, "Crossing deadline expired"))
}

fn send(s: &mut TcpStream, mut bytes: &[u8], end: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        s.set_write_timeout(Some(remaining(end)?))?;
        match s.write(bytes) {
            Ok(0) => return Err(invalid("Crossing socket closed during send")),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
