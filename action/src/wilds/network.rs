//! Bounded, read-only observer streams on trusted loopback connections.
//! Only a completed group of receipts lets the host publish its next save.
#[cfg(taktvale_suite)]
mod client;
pub mod record;
#[cfg(taktvale_suite)]
mod server;
#[cfg(all(test, taktvale_suite))]
mod tests;

#[cfg(taktvale_suite)]
pub use client::{Follow, follow};
#[cfg(taktvale_suite)]
pub use server::{Broadcast, broadcast};

use super::feed::View;
#[cfg(taktvale_suite)]
mod socket;
use serde::Serialize;
use sha2::{Digest, Sha256};
#[cfg(taktvale_suite)]
use socket::*;
use std::io;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

const PERIOD: u32 = 6;
const FULL_PERIOD: u32 = 60;
const LIMIT: u32 = 3600;
const HELLO: usize = 101;
const START: usize = 12;

fn valid_tip(tip: &str) -> bool {
    tip.len() == 64
        && tip
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn next(tick: u32, stop: u32) -> u32 {
    (tick + PERIOD).min(stop)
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
