//! A distribution identity has one TLS purpose and no voting or gameplay role.
use super::super::super::{certificates::fingerprint, checksum, digest};
use super::{
    Channel, ClientConfig, ClientConnection, CommonState, Peer, Result, SingleCertAndKey, Socket,
    StreamOwned, UnixTime, check_server, connector, identity, invalid, listener, roots, verifier,
};
use crate::publication;
use rcgen::ExtendedKeyUsagePurpose;
use rustls::{
    ServerConfig, ServerConnection,
    pki_types::{CertificateDer, ServerName},
    sign::CertifiedKey,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    net::TcpStream,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use time::OffsetDateTime;

const NAME: &str = "publisher.trust.invalid";
const ALPN: &[u8] = b"taktvale-trust/1";
const KEYS: &str = "distribution.json";
pub const HOSTS: usize = 32;
pub const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    version: u8,
    pub cluster: String,
    pub anchor: String,
    pub revision: u32,
    pub digest: String,
    issuer: String,
    publisher: String,
    pub hosts: Vec<String>,
}

impl Feed {
    pub fn id(&self) -> String {
        checksum(b"taktvale-trust-feed-v1\0", self)
    }

    pub fn provision(
        dir: &Path,
        cluster: &str,
        anchor: &str,
        revision: u32,
        digest: String,
        count: usize,
    ) -> Result<Self> {
        if !(1..=HOSTS).contains(&count) {
            return Err(invalid("invalid_host_count"));
        }
        let now = OffsetDateTime::now_utc();
        identity::issue(now, |root, issuer| {
            identity::directory(dir)?;
            let mut dirs = Vec::with_capacity(count + 1);
            let mut hosts = Vec::with_capacity(count);
            let mut publisher = String::new();
            for index in 0..=count {
                let (label, name, usage) = if index == 0 {
                    (
                        "publisher".into(),
                        NAME.to_owned(),
                        ExtendedKeyUsagePurpose::ServerAuth,
                    )
                } else {
                    (
                        format!("host-{index}"),
                        format!("host-{index}.trust.invalid"),
                        ExtendedKeyUsagePurpose::ClientAuth,
                    )
                };
                let location = dir.join(&label);
                let name = ServerName::try_from(name).map_err(|_| invalid("invalid_feed_name"))?;
                let pin =
                    identity::write_leaf(&location, root, issuer, now, &label, &name, vec![usage])?
                        .fingerprint()?;
                if index == 0 {
                    publisher = pin;
                } else {
                    hosts.push(pin);
                }
                dirs.push(location);
            }
            let feed = Self {
                version: 1,
                cluster: cluster.into(),
                anchor: anchor.into(),
                revision,
                digest,
                issuer: fingerprint(root),
                publisher,
                hosts,
            };
            let data = serde_json::to_vec(&feed)?;
            for location in dirs {
                identity::publish(&location.join(KEYS), &data)?;
            }
            Ok(feed)
        })
    }

    fn load(dir: &Path) -> Result<(Self, CertificateDer<'static>, CertifiedKey)> {
        let dir = publication::directory(dir)?;
        let raw = publication::read(&dir.join(KEYS), 4096)?;
        let feed: Self = serde_json::from_slice(&raw).map_err(|_| invalid("invalid_trust_feed"))?;
        let (root, key) = identity::read(&dir)?;
        let pins: BTreeSet<_> = feed.hosts.iter().collect();
        if feed.version != 1
            || !(1..=HOSTS).contains(&feed.hosts.len())
            || !digest(&feed.cluster)
            || !digest(&feed.anchor)
            || !digest(&feed.digest)
            || feed.issuer != fingerprint(&root)
            || !digest(&feed.publisher)
            || !feed.hosts.iter().all(|pin| digest(pin))
            || pins.len() != feed.hosts.len()
            || pins.contains(&feed.publisher)
            || serde_json::to_vec(&feed)? != raw
        {
            return Err(invalid("invalid_trust_feed"));
        }
        Ok((feed, root, key))
    }

    fn host(&self, pin: &str) -> Result<usize> {
        self.hosts
            .iter()
            .position(|p| p == pin)
            .map(|n| n + 1)
            .ok_or_else(|| invalid("unknown_distribution_host"))
    }
}

fn peer(conn: &CommonState) -> Result<String> {
    if conn.is_handshaking() || conn.alpn_protocol() != Some(ALPN) {
        return Err(invalid("wrong_distribution_protocol"));
    }
    let leaf = conn
        .peer_certificates()
        .and_then(|chain| chain.first())
        .ok_or_else(|| invalid("missing_distribution_identity"))?;
    Ok(fingerprint(leaf))
}

pub struct Publisher {
    pub feed: Feed,
    config: Arc<ServerConfig>,
}

impl Publisher {
    pub fn open(dir: &Path) -> Result<Self> {
        let (feed, root, key) = Feed::load(dir)?;
        let store = roots(root)?;
        if fingerprint(&key.cert[0]) != feed.publisher {
            return Err(invalid("wrong_publisher"));
        }
        check_server(&key.cert[0], &store, UnixTime::now())?;
        let config = listener(
            verifier(store)?,
            Arc::new(SingleCertAndKey::from(key)),
            ALPN,
        )?;
        Ok(Self { feed, config })
    }

    pub fn accept(&self, tcp: TcpStream) -> Result<(usize, Channel)> {
        let mut socket = Socket::new(tcp, Instant::now() + TIMEOUT)?;
        let mut conn = ServerConnection::new(self.config.clone())
            .map_err(|_| invalid("invalid_trust_feed"))?;
        conn.complete_io(&mut socket)?;
        let host = self.feed.host(&peer(&conn)?)?;
        Ok((
            host,
            Channel::new(StreamOwned::new(conn, socket), Peer::Distribution),
        ))
    }
}

pub struct Subscriber {
    pub feed: Feed,
    pub host: usize,
    config: Arc<ClientConfig>,
}

impl Subscriber {
    pub fn open(dir: &Path) -> Result<Self> {
        let (feed, root, key) = Feed::load(dir)?;
        let host = feed.host(&fingerprint(&key.cert[0]))?;
        verifier(roots(root.clone())?)?
            .verify_client_cert(&key.cert[0], &[], UnixTime::now())
            .map_err(|_| invalid("invalid_distribution_host"))?;
        let config = connector(root, Arc::new(SingleCertAndKey::from(key)), ALPN)?;
        Ok(Self { feed, host, config })
    }

    pub fn connect(&self, tcp: TcpStream, end: Instant) -> Result<Channel> {
        let mut socket = Socket::new(tcp, end)?;
        let name = ServerName::try_from(NAME).map_err(|_| invalid("invalid_feed_name"))?;
        let mut conn = ClientConnection::new(self.config.clone(), name)
            .map_err(|_| invalid("invalid_trust_feed"))?;
        conn.complete_io(&mut socket)?;
        if peer(&conn)? != self.feed.publisher {
            return Err(invalid("wrong_publisher"));
        }
        Ok(Channel::new(
            StreamOwned::new(conn, socket),
            Peer::Distribution,
        ))
    }
}
