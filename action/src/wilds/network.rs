//! Bounded, read-only observer streams on trusted loopback connections.
//! Only a completed group of receipts lets the host publish its next save.
mod client;
pub mod record;
mod server;
#[cfg(test)]
mod tests;

pub use client::{Follow, follow};
pub use server::{Broadcast, broadcast};

use super::feed::View;
use crate::party::{TURN_BUDGET, configure, invalid};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    io::{self, IoSlice, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

const JOIN: Duration = Duration::from_secs(30);
const PERIOD: u32 = 6;
const FULL_PERIOD: u32 = 60;
const LIMIT: u32 = 3600;
const HELLO: usize = 101;
const ACK: usize = 37;
const START: usize = 12;
const FINISH: usize = 68;

fn valid_tip(tip: &str) -> bool {
    tip.len() == 64
        && tip
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn next(tick: u32, stop: u32) -> u32 {
    (tick + PERIOD).min(stop)
}

fn connect(socket: &TcpStream) -> io::Result<()> {
    configure(socket)?;
    socket.set_write_timeout(Some(TURN_BUDGET))
}

fn write_before(stream: &mut TcpStream, bytes: &[u8], end: Instant) -> io::Result<()> {
    send_parts(stream, &mut [IoSlice::new(bytes)], end)
}

fn send_parts(
    stream: &mut TcpStream,
    mut parts: &mut [IoSlice<'_>],
    end: Instant,
) -> io::Result<()> {
    while !parts.is_empty() {
        let Some(left) = end
            .checked_duration_since(Instant::now())
            .filter(|t| !t.is_zero())
        else {
            return Err(io::ErrorKind::TimedOut.into());
        };
        stream.set_write_timeout(Some(left))?;
        match stream.write_vectored(parts) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => IoSlice::advance_slices(&mut parts, n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn hello(slot: u8, source: &[u8; 32], tip: &str) -> [u8; HELLO] {
    let mut packet = [0; HELLO];
    packet[..4].copy_from_slice(b"RWL1");
    packet[4] = slot;
    packet[5..37].copy_from_slice(source);
    packet[37..].copy_from_slice(tip.as_bytes());
    packet
}

fn receipt(tick: u32, checksum: Option<[u8; 32]>) -> [u8; ACK] {
    let mut ack = [0; ACK];
    ack[0] = u8::from(checksum.is_some());
    ack[1..5].copy_from_slice(&tick.to_le_bytes());
    if let Some(sum) = checksum {
        ack[5..].copy_from_slice(&sum);
    }
    ack
}

#[derive(Default, Debug, Serialize, PartialEq, Eq)]
struct Totals {
    confirmed: u32,
    requests: u32,
    full: u32,
    deltas: u32,
    payload_bytes: u64,
    full_only_bytes: u64,
    host_bytes: u64,
    observer_bytes: u64,
}

impl Totals {
    fn new() -> Self {
        Self {
            host_bytes: START as u64,
            observer_bytes: HELLO as u64,
            ..Self::default()
        }
    }
    fn packet(&mut self, len: usize, full: bool) {
        if full {
            self.full += 1;
        } else {
            self.deltas += 1;
        }
        self.payload_bytes += len as u64;
        self.host_bytes += len as u64 + 2;
        self.observer_bytes += ACK as u64;
    }
}

struct History {
    totals: Totals,
    hash: Sha256,
}
impl History {
    fn new() -> Self {
        Self {
            totals: Totals::new(),
            hash: Sha256::new(),
        }
    }
    fn accept(&mut self, view: &View, sum: [u8; 32]) {
        self.totals.confirmed += 1;
        self.totals.full_only_bytes += view.full_len() as u64;
        self.hash.update(sum);
    }
    fn digest(&self) -> String {
        format!("{:x}", self.hash.clone().finalize())
    }
}
