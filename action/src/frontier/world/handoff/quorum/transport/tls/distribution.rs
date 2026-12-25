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
const KEYS: &str = "distribution.json";
pub const HOSTS: usize = 32;
pub const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Publishers {
    Single(String),
    Replicated {
        servers: [String; 3],
        forwarders: [String; 2],
    },
    Managers {
        servers: [String; 3],
        operators: [String; 2],
        distribution: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Caller {
    Host(usize),
    Forwarder(usize),
    Manager(usize),
    Operator(usize),
    Reader(usize),
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Enrollment<'a> {
    Single,
    Redundant,
    Managed,
    Managers(&'a str),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    version: u8,
    pub cluster: String,
    pub anchor: String,
    pub revision: u32,
    pub digest: String,
    issuer: String,
    publisher: Publishers,
    pub hosts: Vec<String>,
}

impl Feed {
    pub fn id(&self) -> String {
        let domain: &[u8] = match self.version {
            1 => b"taktvale-trust-feed-v1\0",
            2 => b"taktvale-trust-feed-v2\0",
            3 => b"taktvale-trust-feed-v3\0",
            _ => b"taktvale-trust-authority-v1\0",
        };
        checksum(domain, self)
    }

    pub fn distribution(&self) -> Option<&str> {
        match &self.publisher {
            Publishers::Managers { distribution, .. } => Some(distribution),
            _ => None,
        }
    }

    pub fn managed(&self) -> bool {
        self.version == 3
    }

    pub fn replicated(&self) -> bool {
        matches!(self.publisher, Publishers::Replicated { .. })
    }

    fn alpn(&self) -> &'static [u8] {
        match self.version {
            1 => b"taktvale-trust/1",
            2 => b"taktvale-trust/2",
            3 => b"taktvale-trust/3.1",
            _ => b"taktvale-trust-authority/2",
        }
    }

    fn pins(&self) -> &[String] {
        match &self.publisher {
            Publishers::Single(pin) => std::slice::from_ref(pin),
            Publishers::Replicated { servers, .. } | Publishers::Managers { servers, .. } => {
                servers
            }
        }
    }

    fn writers(&self) -> &[String] {
        match &self.publisher {
            Publishers::Single(_) => &[],
            Publishers::Replicated { forwarders, .. } => forwarders,
            Publishers::Managers { operators, .. } => operators,
        }
    }

    pub fn provision(
        dir: &Path,
        cluster: &str,
        anchor: &str,
        revision: u32,
        digest: String,
        count: usize,
        group: Enrollment<'_>,
    ) -> Result<Self> {
        if !(1..=HOSTS).contains(&count) {
            return Err(invalid("invalid_host_count"));
        }
        let management = matches!(group, Enrollment::Managers(_));
        let now = OffsetDateTime::now_utc();
        identity::issue(now, |root, issuer| {
            identity::directory(dir)?;
            let mut dirs = Vec::new();
            let mut issue = |label: String, server: bool| -> Result<String> {
                let (name, usage) = if server {
                    (NAME.to_owned(), ExtendedKeyUsagePurpose::ServerAuth)
                } else {
                    (
                        format!("{label}.trust.invalid"),
                        ExtendedKeyUsagePurpose::ClientAuth,
                    )
                };
                let mut usage = vec![usage];
                if management && server {
                    usage.push(ExtendedKeyUsagePurpose::ClientAuth);
                }
                let location = dir.join(&label);
                let name = ServerName::try_from(name).map_err(|_| invalid("invalid_feed_name"))?;
                let pin = identity::write_leaf(&location, root, issuer, now, &label, &name, usage)?
                    .fingerprint()?;
                dirs.push(location);
                Ok(pin)
            };
            let publisher = if let Enrollment::Managers(distribution) = group {
                Publishers::Managers {
                    servers: [
                        issue("manager-1".into(), true)?,
                        issue("manager-2".into(), true)?,
                        issue("manager-3".into(), true)?,
                    ],
                    operators: [
                        issue("operator-1".into(), false)?,
                        issue("operator-2".into(), false)?,
                    ],
                    distribution: distribution.to_owned(),
                }
            } else if group != Enrollment::Single {
                Publishers::Replicated {
                    servers: [
                        issue("publisher-1".into(), true)?,
                        issue("publisher-2".into(), true)?,
                        issue("publisher-3".into(), true)?,
                    ],
                    forwarders: [
                        issue("forwarder-1".into(), false)?,
                        issue("forwarder-2".into(), false)?,
                    ],
                }
            } else {
                Publishers::Single(issue("publisher".into(), true)?)
            };
            let label = if management { "reader" } else { "host" };
            let hosts = (1..=count)
                .map(|n| issue(format!("{label}-{n}"), false))
                .collect::<Result<_>>()?;
            let feed = Self {
                version: match group {
                    Enrollment::Single => 1,
                    Enrollment::Redundant => 2,
                    Enrollment::Managed => 3,
                    Enrollment::Managers(_) => 4,
                },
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
        let mut pins = BTreeSet::new();
        let layout = match (&feed.publisher, feed.version) {
            (Publishers::Single(_), 1) | (Publishers::Replicated { .. }, 2 | 3) => true,
            (Publishers::Managers { distribution, .. }, 4) => {
                feed.hosts.len() == 2 && digest(distribution)
            }
            _ => false,
        };
        if !layout
            || !(1..=HOSTS).contains(&feed.hosts.len())
            || !digest(&feed.cluster)
            || !digest(&feed.anchor)
            || !digest(&feed.digest)
            || feed.issuer != fingerprint(&root)
            || !feed
                .hosts
                .iter()
                .chain(feed.pins())
                .chain(feed.writers())
                .all(|pin| digest(pin) && pins.insert(pin))
            || serde_json::to_vec(&feed)? != raw
        {
            return Err(invalid("invalid_trust_feed"));
        }
        Ok((feed, root, key))
    }

    fn caller(&self, pin: &str) -> Result<Caller> {
        let management = self.distribution().is_some();
        if management && let Some(i) = self.pins().iter().position(|p| p == pin) {
            return Ok(Caller::Manager(i + 1));
        }
        if let Some(i) = self.hosts.iter().position(|p| p == pin) {
            return Ok(if management {
                Caller::Reader(i + 1)
            } else {
                Caller::Host(i + 1)
            });
        }
        self.writers()
            .iter()
            .position(|p| p == pin)
            .map(|i| {
                if management {
                    Caller::Operator(i + 1)
                } else {
                    Caller::Forwarder(i + 1)
                }
            })
            .ok_or_else(|| invalid("unknown_distribution_host"))
    }
}

fn peer(conn: &CommonState, feed: &Feed) -> Result<String> {
    if conn.is_handshaking() || conn.alpn_protocol() != Some(feed.alpn()) {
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
    pub number: usize,
    config: Arc<ServerConfig>,
}

impl Publisher {
    pub fn open(dir: &Path) -> Result<Self> {
        let (feed, root, key) = Feed::load(dir)?;
        let store = roots(root)?;
        let pin = fingerprint(&key.cert[0]);
        let number = feed
            .pins()
            .iter()
            .position(|p| *p == pin)
            .ok_or_else(|| invalid("wrong_publisher"))?
            + 1;
        check_server(&key.cert[0], &store, UnixTime::now())?;
        let config = listener(
            verifier(store)?,
            Arc::new(SingleCertAndKey::from(key)),
            feed.alpn(),
        )?;
        Ok(Self {
            feed,
            number,
            config,
        })
    }

    pub fn accept(&self, tcp: TcpStream) -> Result<(Caller, Channel)> {
        let mut socket = Socket::new(tcp, Instant::now() + TIMEOUT)?;
        let mut conn = ServerConnection::new(self.config.clone())
            .map_err(|_| invalid("invalid_trust_feed"))?;
        conn.complete_io(&mut socket)?;
        let caller = self.feed.caller(&peer(&conn, &self.feed)?)?;
        Ok((
            caller,
            Channel::new(StreamOwned::new(conn, socket), Peer::Distribution),
        ))
    }
}

pub struct Client {
    pub feed: Feed,
    pub caller: Caller,
    config: Arc<ClientConfig>,
}

impl Client {
    pub fn open(dir: &Path) -> Result<Self> {
        let (feed, root, key) = Feed::load(dir)?;
        let caller = feed.caller(&fingerprint(&key.cert[0]))?;
        verifier(roots(root.clone())?)?
            .verify_client_cert(&key.cert[0], &[], UnixTime::now())
            .map_err(|_| invalid("invalid_distribution_host"))?;
        let config = connector(root, Arc::new(SingleCertAndKey::from(key)), feed.alpn())?;
        Ok(Self {
            feed,
            caller,
            config,
        })
    }

    pub fn connect(&self, tcp: TcpStream, end: Instant, index: usize) -> Result<Channel> {
        let mut socket = Socket::new(tcp, end)?;
        let name = ServerName::try_from(NAME).map_err(|_| invalid("invalid_feed_name"))?;
        let mut conn = ClientConnection::new(self.config.clone(), name)
            .map_err(|_| invalid("invalid_trust_feed"))?;
        conn.complete_io(&mut socket)?;
        // Multiple ports can lead to the same process, particularly through relays.
        if self.feed.pins().get(index) != Some(&peer(&conn, &self.feed)?) {
            return Err(invalid("wrong_publisher"));
        }
        Ok(Channel::new(
            StreamOwned::new(conn, socket),
            Peer::Distribution,
        ))
    }
}
