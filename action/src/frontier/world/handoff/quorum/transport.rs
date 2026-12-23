//! One bounded exchange per TCP connection. Authentication finishes before framing.
#[cfg(feature = "region-tls")]
mod identity;
#[cfg(feature = "region-tls")]
mod tls;

use super::{Member, Result, invalid};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{ErrorKind, Read, Write},
    net::TcpStream,
    path::Path,
    time::{Duration, Instant},
};

/// Issue one private identity per voter and two independent input clients.
pub fn provision_tls(dir: &Path, cluster: &str) -> Result<()> {
    #[cfg(feature = "region-tls")]
    return identity::provision(dir, cluster);
    #[cfg(not(feature = "region-tls"))]
    {
        let _ = (dir, cluster);
        Err(invalid("region_tls_not_built"))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Endpoint {
    Voter,
    Client,
}

#[derive(Default)]
pub(super) enum Transport {
    #[default]
    Loopback,
    #[cfg(feature = "region-tls")]
    Secure(Box<tls::Tls>),
}

impl Transport {
    pub fn load(dir: &Path, cluster: &str, member: Option<Member>) -> Result<Self> {
        #[cfg(feature = "region-tls")]
        return Ok(Self::Secure(Box::new(tls::Tls::load(
            dir, cluster, member,
        )?)));
        #[cfg(not(feature = "region-tls"))]
        {
            let _ = (dir, cluster, member);
            Err(invalid("region_tls_not_built"))
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Loopback => "plaintext-loopback",
            #[cfg(feature = "region-tls")]
            Self::Secure(_) => "mtls-1.3",
        }
    }

    pub fn connect(&self, tcp: TcpStream, member: Member, end: Instant) -> Result<Channel> {
        let socket = Socket::new(tcp, end)?;
        match self {
            Self::Loopback => Ok(Channel::new(socket, Some(member))),
            #[cfg(feature = "region-tls")]
            Self::Secure(tls) => tls.connect(socket, member),
        }
    }

    pub fn accept(&self, tcp: TcpStream, endpoint: Endpoint) -> Result<Channel> {
        let seconds = match endpoint {
            Endpoint::Voter => 3,
            Endpoint::Client => 2,
        };
        let socket = Socket::new(tcp, Instant::now() + Duration::from_secs(seconds))?;
        match self {
            Self::Loopback => Ok(Channel::new(socket, None)),
            #[cfg(feature = "region-tls")]
            Self::Secure(tls) => tls.accept(socket, endpoint),
        }
    }
}

// Refresh the OS timeout inside every read and write, including those hidden
// inside a TLS handshake. Partial records cannot renew a worker's budget.
struct Socket {
    tcp: TcpStream,
    end: Instant,
}

impl Socket {
    fn new(tcp: TcpStream, end: Instant) -> Result<Self> {
        crate::party::configure(&tcp)?;
        Ok(Self { tcp, end })
    }

    fn left(&self) -> Result<Duration> {
        self.end
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| ErrorKind::TimedOut.into())
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.tcp.set_read_timeout(Some(self.left()?))?;
        self.tcp.read(buf)
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        self.tcp.set_write_timeout(Some(self.left()?))?;
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> Result<()> {
        self.tcp.flush()
    }
}

trait Wire: Read + Write {
    fn socket(&mut self) -> &mut Socket;
    fn finish(&mut self) {}
}

impl Wire for Socket {
    fn socket(&mut self) -> &mut Socket {
        self
    }
}

pub(super) struct Channel {
    io: Box<dyn Wire>,
    peer: Option<Member>,
}

impl Channel {
    fn new(io: impl Wire + 'static, peer: Option<Member>) -> Self {
        Self {
            io: Box::new(io),
            peer,
        }
    }

    pub fn permits(&self, claimed: Member) -> bool {
        self.peer.is_none_or(|peer| peer == claimed)
    }

    pub fn read<T: DeserializeOwned>(&mut self, limit: usize) -> Result<T> {
        let mut header = [0; 4];
        self.io.read_exact(&mut header)?;
        let n = u32::from_le_bytes(header) as usize;
        if n > limit {
            return Err(invalid("frame_limit"));
        }
        let mut bytes = vec![0; n];
        self.io.read_exact(&mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn write<T: Serialize>(&mut self, message: &T, limit: usize) -> Result<()> {
        let mut bytes = vec![0; 4];
        serde_json::to_writer(&mut bytes, message)?;
        let n = bytes.len() - 4;
        if n > limit {
            return Err(invalid("frame_limit"));
        }
        bytes[..4].copy_from_slice(&(n as u32).to_le_bytes());
        self.io.write_all(&bytes)
    }

    pub fn request<T: Serialize>(&mut self, message: &T, limit: usize, end: Instant) -> Result<()> {
        self.write(message, limit)?;
        self.io.flush()?;
        self.io.socket().end = end;
        Ok(())
    }

    pub fn reply<T: Serialize>(&mut self, message: &T, limit: usize) -> Result<()> {
        self.io.socket().end = Instant::now() + crate::party::TIMEOUT;
        self.write(message, limit)?;
        self.io.finish();
        self.io.flush()
    }
}
