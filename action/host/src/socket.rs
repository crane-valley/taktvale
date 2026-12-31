use crate::invalid;
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    time::Duration,
};

pub const TIMEOUT: Duration = Duration::from_secs(8);
pub const LOBBY_BUDGET: Duration = Duration::from_secs(120);
pub const TURN_BUDGET: Duration = Duration::from_secs(2);

pub fn address(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}

/// The port in `127.0.0.1:PORT`. No other address is accepted.
pub fn port(text: &str) -> io::Result<u16> {
    text.parse()
        .ok()
        .filter(|address: &SocketAddrV4| *address.ip() == Ipv4Addr::LOCALHOST)
        .map(|address| address.port())
        .ok_or_else(|| invalid("Expected 127.0.0.1:PORT"))
}

// A busy computer wakes a thread late from a sleep but at once for its data:
// with sleeps 5 of 100 turns took 60 ms there instead of 0.6 ms.
pub fn await_news(stream: &TcpStream) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_millis(10)))?;
    let _ = stream.peek(&mut [0]);
    stream.set_nonblocking(true)
}
