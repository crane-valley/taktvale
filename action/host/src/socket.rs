use crate::invalid;
use std::{
    io::{self, ErrorKind, Read},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    time::{Duration, Instant},
};

pub const TIMEOUT: Duration = Duration::from_secs(8);
pub const LOBBY_BUDGET: Duration = Duration::from_secs(120);
pub const TURN_BUDGET: Duration = Duration::from_secs(2);

pub fn address(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}

pub fn configure(socket: &TcpStream) -> io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))
}

pub fn take<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut data = [0; N];
    input.read_exact(&mut data)?;
    Ok(data)
}
pub fn read_before<const N: usize>(stream: &mut TcpStream, end: Instant) -> io::Result<[u8; N]> {
    let mut packet = [0; N];
    read_slice_before(stream, end, &mut packet)?;
    Ok(packet)
}

pub fn read_slice_before(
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
