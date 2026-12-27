//! One bounded exchange per TCP connection. Authentication finishes before framing.
#[cfg(feature = "region-tls")]
mod identity;
#[cfg(feature = "region-tls")]
mod tls;
#[cfg(feature = "region-tls")]
pub(super) use tls::membership::PoolKeys;
#[cfg(feature = "region-tls")]
mod voters;
#[cfg(feature = "region-tls")]
pub use voters::distribution::{
    administer_trust, bridge_trust, checkpoint_authority, follow_redundant_trust, follow_trust,
    inspect_authority, provision_distribution, provision_managed_distribution,
    provision_redundant_distribution, publish_trust, replicate_trust, serve_manager,
};

use super::{
    Member, Result,
    certificates::{Certificates, Update},
    invalid,
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{ErrorKind, Read, Write},
    net::TcpStream,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// Issue one private identity per voter and two independent input clients.
pub fn provision_tls(dir: &Path, cluster: &str) -> Result<()> {
    provision(dir, cluster, false)
}

/// Issue a separate set for a steward, four named players and their voters.
pub fn provision_players(dir: &Path, cluster: &str) -> Result<()> {
    provision(dir, cluster, true)
}

/// Generate a new local key. Only the returned public pair goes to the operator.
pub fn renew_identity(
    dir: &Path,
    cluster: &str,
    subject: &str,
    trusted: &Path,
) -> Result<serde_json::Value> {
    #[cfg(feature = "region-tls")]
    return identity::renew(dir, cluster, subject, trusted);
    #[cfg(not(feature = "region-tls"))]
    {
        let _ = (dir, cluster, subject, trusted);
        Err(invalid("region_tls_not_built"))
    }
}

/// Start an opt-in voter directory using the original public authority.
pub fn create_voter_trust(dir: &Path, cluster: &str, trusted: &Path) -> Result<serde_json::Value> {
    #[cfg(feature = "region-tls")]
    return voters::create(dir, cluster, trusted);
    #[cfg(not(feature = "region-tls"))]
    {
        let _ = (dir, cluster, trusted);
        Err(invalid("region_tls_not_built"))
    }
}

/// Select a replacement public report and local key slot or revoke a member.
pub fn change_voter_trust(
    dir: &Path,
    revision: u32,
    member: &str,
    install: Option<(std::num::NonZeroU32, &Path)>,
) -> Result<serde_json::Value> {
    #[cfg(feature = "region-tls")]
    return voters::change(dir, revision, Member::parse(member)?, install);
    #[cfg(not(feature = "region-tls"))]
    {
        let _ = (dir, revision, member, install);
        Err(invalid("region_tls_not_built"))
    }
}

fn provision(dir: &Path, cluster: &str, players: bool) -> Result<()> {
    #[cfg(feature = "region-tls")]
    return identity::provision(dir, cluster, players);
    #[cfg(not(feature = "region-tls"))]
    {
        let _ = (dir, cluster, players);
        Err(invalid("region_tls_not_built"))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Endpoint {
    Voter,
    Client,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Peer {
    Loopback,
    #[cfg(feature = "region-tls")]
    Distribution,
    #[cfg(feature = "region-tls")]
    Membership,
    Voter(Member),
    #[cfg(feature = "region-tls")]
    PlayerVoter(Member),
    #[cfg(feature = "region-tls")]
    Controller,
    #[cfg(feature = "region-tls")]
    Steward,
    #[cfg(feature = "region-tls")]
    Player(usize),
}

impl Peer {
    fn member(self) -> Option<Member> {
        match self {
            Self::Voter(member) => Some(member),
            #[cfg(feature = "region-tls")]
            Self::PlayerVoter(member) => Some(member),
            _ => None,
        }
    }

    #[cfg(feature = "region-tls")]
    fn subject(self) -> Option<super::certificates::Subject> {
        use super::certificates::Subject;
        match self {
            Self::Player(index) if index < 4 => Some(Subject::ALL[index]),
            Self::Steward => Some(Subject::Steward),
            _ => None,
        }
    }

    #[cfg(feature = "region-tls")]
    fn players(self) -> bool {
        matches!(self, Self::PlayerVoter(_) | Self::Steward | Self::Player(_))
    }
}

#[derive(Default)]
pub(super) enum Transport {
    #[default]
    Loopback,
    #[cfg(feature = "region-tls")]
    Secure(Arc<tls::Tls>),
    #[cfg(feature = "region-tls")]
    Managed(Box<voters::Managed>),
}

impl Transport {
    pub fn load(dir: &Path, cluster: &str, member: Option<Member>) -> Result<Self> {
        #[cfg(feature = "region-tls")]
        return Ok(Self::Secure(Arc::new(tls::Tls::load(
            dir, cluster, member,
        )?)));
        #[cfg(not(feature = "region-tls"))]
        {
            let _ = (dir, cluster, member);
            Err(invalid("region_tls_not_built"))
        }
    }

    pub fn configured(
        dir: &Path,
        cluster: &str,
        member: Option<Member>,
        trust: Option<&Path>,
    ) -> Result<Self> {
        let Some(trust) = trust else {
            return Self::load(dir, cluster, member);
        };
        #[cfg(feature = "region-tls")]
        return voters::Managed::open(dir, cluster, member, trust)
            .map(Box::new)
            .map(Self::Managed);
        #[cfg(not(feature = "region-tls"))]
        {
            let _ = trust;
            Err(invalid("region_tls_not_built"))
        }
    }

    #[cfg(feature = "region-tls")]
    fn current(&self) -> Result<Arc<tls::Tls>> {
        match self {
            Self::Loopback => Err(invalid("region_tls_required")),
            Self::Secure(tls) => Ok(tls.clone()),
            Self::Managed(keys) => keys.current(),
        }
    }

    pub fn players(&self) -> bool {
        match self {
            Self::Loopback => false,
            #[cfg(feature = "region-tls")]
            Self::Secure(tls) => tls.players(),
            #[cfg(feature = "region-tls")]
            Self::Managed(_) => true,
        }
    }

    pub fn check_update(&self, update: &Update) -> Result<()> {
        #[cfg(feature = "region-tls")]
        if self.players() {
            return self.current()?.check_update(update);
        }
        let _ = update;
        Err(invalid("access_denied"))
    }

    pub fn check_replacement(&self, replacement: &Self) -> Result<()> {
        #[cfg(feature = "region-tls")]
        if let (Self::Secure(old), Self::Secure(new)) = (self, replacement)
            && old.local.subject().is_some()
            && old.local == new.local
            && new.renewed
            && old.voters == new.voters
        {
            return Ok(());
        }
        #[cfg(feature = "region-tls")]
        if let (Self::Managed(old), Self::Managed(new)) = (self, replacement)
            && old.local.subject().is_some()
            && old.local == new.local
            && new.renewed
            && old.anchor == new.anchor
            && old.permits(new)?
        {
            return Ok(());
        }
        let _ = replacement;
        Err(invalid("wrong_replacement_identity"))
    }

    pub fn local_player(&self) -> Option<usize> {
        #[cfg(feature = "region-tls")]
        {
            let peer = match self {
                Self::Loopback => Peer::Loopback,
                Self::Secure(tls) => tls.local,
                Self::Managed(keys) => keys.local,
            };
            if let Peer::Player(index) = peer {
                return Some(index);
            }
        }
        None
    }

    pub fn can_probe(&self) -> bool {
        #[cfg(feature = "region-tls")]
        if let Self::Managed(keys) = self {
            return keys.current().is_ok();
        }
        true
    }

    pub fn recovery_grace(&self, owner: Member) -> Duration {
        #[cfg(feature = "region-tls")]
        if let Self::Managed(keys) = self {
            return keys.recovery_grace(owner);
        }
        #[cfg(not(feature = "region-tls"))]
        let _ = owner;
        Duration::ZERO
    }

    pub fn trust_status(&self) -> Option<serde_json::Value> {
        #[cfg(feature = "region-tls")]
        if let Self::Managed(keys) = self {
            return Some(keys.status());
        }
        None
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Loopback => "plaintext-loopback",
            #[cfg(feature = "region-tls")]
            Self::Secure(_) | Self::Managed(_) => "mtls-1.3",
        }
    }

    pub fn connect(&self, tcp: TcpStream, member: Member, end: Instant) -> Result<Channel> {
        let socket = Socket::new(tcp, end)?;
        match self {
            Self::Loopback => Ok(Channel::new(socket, Peer::Voter(member))),
            #[cfg(feature = "region-tls")]
            _ => self.current()?.connect(socket, member),
        }
    }

    pub fn accept_client(&self, tcp: TcpStream, policy: &Arc<Certificates>) -> Result<Channel> {
        #[cfg(feature = "region-tls")]
        if self.players() {
            let socket = Socket::new(tcp, Instant::now() + Duration::from_secs(2))?;
            return self
                .current()?
                .accept_with(socket, Endpoint::Client, Some(policy));
        }
        let _ = policy;
        self.accept(tcp, Endpoint::Client)
    }

    pub fn accept(&self, tcp: TcpStream, endpoint: Endpoint) -> Result<Channel> {
        let seconds = match endpoint {
            Endpoint::Voter => 3,
            Endpoint::Client => 2,
        };
        let socket = Socket::new(tcp, Instant::now() + Duration::from_secs(seconds))?;
        match self {
            Self::Loopback => Ok(Channel::new(socket, Peer::Loopback)),
            #[cfg(feature = "region-tls")]
            _ => self.current()?.accept(socket, endpoint),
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
    #[cfg(feature = "region-tls")]
    epoch: Option<Arc<voters::Epoch>>,
    pub peer: Peer,
}

impl Channel {
    fn new(io: impl Wire + 'static, peer: Peer) -> Self {
        Self {
            io: Box::new(io),
            #[cfg(feature = "region-tls")]
            epoch: None,
            peer,
        }
    }

    fn check_epoch(&self) -> Result<()> {
        #[cfg(feature = "region-tls")]
        if let Some(epoch) = &self.epoch
            && !epoch.current()?
        {
            return Err(invalid("voter_trust_changed"));
        }
        Ok(())
    }

    pub fn permits(&self, claimed: Member) -> bool {
        self.peer == Peer::Loopback || self.peer.member() == Some(claimed)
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
        self.check_epoch()?;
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
        self.check_epoch()?;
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
