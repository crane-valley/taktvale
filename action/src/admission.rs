//! Where the existing game servers accept a connection. Online rooms have no
//! local listening port. A verified channel carries one immutable seat.
#[cfg(feature = "online-play")]
use std::sync::mpsc::{Receiver, TryRecvError};
use std::{
    io,
    net::{SocketAddr, TcpListener, TcpStream},
};

pub(crate) struct Permit {
    pub seat: u8,
    pub channel: std::sync::Weak<()>,
}

impl Permit {
    pub fn closed(&self) -> bool {
        self.channel.strong_count() == 0
    }
}

pub(crate) enum Admission {
    Local(TcpListener),
    #[cfg(feature = "online-play")]
    Online(Receiver<(TcpStream, Permit)>),
}

impl Admission {
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        match self {
            Self::Local(listener) => listener.local_addr(),
            #[cfg(feature = "online-play")]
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
            #[cfg(feature = "online-play")]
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
