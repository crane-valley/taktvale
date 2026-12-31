use super::{HELLO, Totals};
use std::{
    io::{self, IoSlice, Write},
    net::TcpStream,
    time::{Duration, Instant},
};
use taktvale_host::socket::{TURN_BUDGET, configure};

pub(super) const JOIN: Duration = Duration::from_secs(30);
pub(super) const ACK: usize = 37;
pub(super) const FINISH: usize = 68;

impl Totals {
    pub(super) fn packet(&mut self, len: usize, full: bool) {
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

pub(super) fn connect(socket: &TcpStream) -> io::Result<()> {
    configure(socket)?;
    socket.set_write_timeout(Some(TURN_BUDGET))
}

pub(super) fn write_before(stream: &mut TcpStream, bytes: &[u8], end: Instant) -> io::Result<()> {
    send_parts(stream, &mut [IoSlice::new(bytes)], end)
}

pub(super) fn send_parts(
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

pub(super) fn hello(slot: u8, source: &[u8; 32], tip: &str) -> [u8; HELLO] {
    let mut packet = [0; HELLO];
    packet[..4].copy_from_slice(b"RWL1");
    packet[4] = slot;
    packet[5..37].copy_from_slice(source);
    packet[37..].copy_from_slice(tip.as_bytes());
    packet
}

pub(super) fn receipt(tick: u32, checksum: Option<[u8; 32]>) -> [u8; ACK] {
    let mut ack = [0; ACK];
    ack[0] = u8::from(checksum.is_some());
    ack[1..5].copy_from_slice(&tick.to_le_bytes());
    if let Some(sum) = checksum {
        ack[5..].copy_from_slice(&sum);
    }
    ack
}
