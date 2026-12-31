#[cfg(feature = "online")]
use std::sync::mpsc::{Receiver, TryRecvError};
use std::{
    io,
    net::{SocketAddr, TcpListener, TcpStream},
};

/// The seat of an authenticated peer, valid while its tunnel is open.
pub struct Permit {
    seat: u8,
    channel: std::sync::Weak<()>,
}

impl Permit {
    /// Call this only for a stream whose peer has proved its identity for `seat`.
    #[cfg(feature = "online")]
    pub fn new(seat: u8, channel: std::sync::Weak<()>) -> Self {
        Self { seat, channel }
    }

    pub fn seat(&self) -> u8 {
        self.seat
    }

    pub fn closed(&self) -> bool {
        self.channel.strong_count() == 0
    }
}

pub enum Admission {
    Local(TcpListener),
    #[cfg(feature = "online")]
    Online(Receiver<(TcpStream, Permit)>),
}

impl Admission {
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        match self {
            Self::Local(listener) => listener.local_addr(),
            #[cfg(feature = "online")]
            Self::Online(_) => Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "No local game listener",
            )),
        }
    }
    pub fn accept(&self) -> io::Result<(TcpStream, Option<Permit>)> {
        match self {
            Self::Local(listener) => {
                let (stream, peer) = listener.accept()?;
                if !peer.ip().is_loopback() {
                    return Err(io::ErrorKind::ConnectionAborted.into());
                }
                Ok((stream, None))
            }
            #[cfg(feature = "online")]
            Self::Online(peers) => match peers.try_recv() {
                Ok((stream, seat)) => Ok((stream, Some(seat))),
                Err(TryRecvError::Empty) => Err(io::ErrorKind::WouldBlock.into()),
                Err(TryRecvError::Disconnected) => Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "Online listener stopped",
                )),
            },
        }
    }
}
