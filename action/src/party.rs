//! Local, trusted lockstep turns for the Bellback experiment.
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
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    time::{Duration, Instant},
};
pub use tape::Timeline;

const PROTOCOL: &[u8; 4] = b"TVP1";
const HELLO: usize = 73;
const ACCEPT: usize = 41;
const OK: u8 = 1;
const BUSY: u8 = 2;
const REJECT: u8 = 3;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(8);
pub const LOBBY_BUDGET: Duration = Duration::from_secs(120);
pub(crate) const TURN_BUDGET: Duration = Duration::from_secs(2);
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

pub(crate) fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}
fn reject(e: crate::hunt::Error) -> io::Error {
    invalid(e.code())
}
pub(crate) fn address(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}
pub(crate) fn configure(socket: &TcpStream) -> io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))
}
pub(crate) fn take<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut data = [0; N];
    input.read_exact(&mut data)?;
    Ok(data)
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

pub(crate) fn read_before<const N: usize>(
    stream: &mut TcpStream,
    end: Instant,
) -> io::Result<[u8; N]> {
    let mut packet = [0; N];
    read_slice_before(stream, end, &mut packet)?;
    Ok(packet)
}

pub(crate) fn read_slice_before(
    stream: &mut TcpStream,
    end: Instant,
    packet: &mut [u8],
) -> io::Result<()> {
    let mut read = 0;
    let mut queued_only = false;
    while read < packet.len() {
        // All seats share one deadline. Later seats can still have a complete
        // input in their socket buffers after a silent peer exhausted it.
        if let Some(left) = end
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
        {
            stream.set_read_timeout(Some(left))?;
        } else if !queued_only {
            stream.set_nonblocking(true)?;
            queued_only = true;
        }
        match stream.read(&mut packet[read..]) {
            Ok(0) => return Err(invalid("Guest closed before submitting a turn")),
            Ok(n) => read += n,
            Err(e) if e.kind() == ErrorKind::Interrupted && !queued_only => continue,
            Err(e) => return Err(e),
        }
    }
    if queued_only {
        stream.set_nonblocking(false)?
    }
    Ok(())
}
