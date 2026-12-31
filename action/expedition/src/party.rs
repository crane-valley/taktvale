mod client;
mod codec;
mod host;
mod tape;
use crate::hunt::{Button, Command, Events, Hunt, Orders, PLAYERS, Script, Summary, Transcript};
pub use client::Client;
pub use codec::*;
pub use host::Host;
use serde::Serialize;
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};
use taktvale_host::{
    invalid,
    socket::{LOBBY_BUDGET, TIMEOUT, TURN_BUDGET, address, configure, read_before, take},
};
pub use tape::Timeline;

const PROTOCOL: &[u8; 4] = b"TVP1";
const HELLO: usize = 73;
const ACCEPT: usize = 41;
const OK: u8 = 1;
const BUSY: u8 = 2;
const REJECT: u8 = 3;
// A fresh join may replay the full prefix before it can send its first input.
const RECEIVE_BUDGET: Duration = Duration::from_millis(crate::hunt::MAX_TICKS as u64)
    .saturating_add(TURN_BUDGET)
    .saturating_add(TIMEOUT.saturating_mul(2));

#[derive(Default, Debug, Serialize, Clone, Copy)]
pub struct Traffic {
    pub accepted: u32,
    pub declined: u32,
    pub lost: u32,
    pub catchup_ticks: u64,
    pub received: u64,
    pub sent: u64,
    pub receipts: u32,
}

fn reject(e: crate::hunt::Error) -> io::Error {
    invalid(e.code())
}
fn checkpoint(t: &Timeline) -> bool {
    t.complete() || t.boundary().is_multiple_of(60)
}

fn hello(t: &Timeline, slot: u8) -> [u8; HELLO] {
    let mut msg = [0; HELLO];
    msg[..4].copy_from_slice(PROTOCOL);
    msg[4] = slot;
    msg[5..37].copy_from_slice(&t.id);
    msg[37..41].copy_from_slice(&t.boundary().to_le_bytes());
    msg[41..].copy_from_slice(&t.fingerprint());
    msg
}
