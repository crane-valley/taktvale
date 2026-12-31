use super::{HELLO, Totals};
use std::{
    io::{self, ErrorKind, IoSlice, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};
use taktvale_host::{
    invalid,
    socket::{TIMEOUT, TURN_BUDGET},
};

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
    socket.set_nonblocking(false)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TURN_BUDGET))
}

pub(super) fn read_before<const N: usize>(
    stream: &mut TcpStream,
    end: Instant,
) -> io::Result<[u8; N]> {
    let mut packet = [0; N];
    read_slice_before(stream, end, &mut packet)?;
    Ok(packet)
}

pub(super) fn read_slice_before(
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
