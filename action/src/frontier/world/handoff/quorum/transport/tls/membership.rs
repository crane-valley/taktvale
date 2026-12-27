//! Admission identities are independent of the current voting configuration.
use super::super::super::{certificates::fingerprint, checksum, digest};
use super::{
    Channel, ClientConfig, ClientConnection, CommonState, Peer, Result, ServerConnection,
    SingleCertAndKey, Socket, StreamOwned, UnixTime, check_server, connector, identity, invalid,
    listener, roots, verifier,
};
use crate::publication;
use rcgen::ExtendedKeyUsagePurpose::{ClientAuth, ServerAuth};
use rustls::{ServerConfig, pki_types::ServerName};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, net::TcpStream, path::Path, sync::Arc, time::Instant};
use time::OffsetDateTime;

const ALPN: &[u8] = b"taktvale-membership/1";
const NAME: &str = "voter.membership.invalid";
const FILE: &str = "enrollment.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    version: u8,
    issuer: String,
    pins: Vec<String>,
}

impl Enrollment {
    fn id(&self, pin: &str) -> Result<u8> {
        self.pins
            .iter()
            .position(|p| p == pin)
            .map(|i| (i + 1) as u8)
            .ok_or_else(|| invalid("unknown_server"))
    }

    fn peer(&self, conn: &CommonState) -> Result<u8> {
        if conn.is_handshaking() || conn.alpn_protocol() != Some(ALPN) {
            return Err(invalid("wrong_pool_protocol"));
        }
        let leaf = conn
            .peer_certificates()
            .and_then(|chain| chain.first())
            .ok_or_else(|| invalid("missing_pool_identity"))?;
        self.id(&fingerprint(leaf))
    }

    fn anchor(&self) -> String {
        checksum(b"taktvale-pool-enrollment-v1\0", self)
    }
}

pub struct PoolKeys {
    pub id: u8,
    enrollment: Enrollment,
    client: Arc<ClientConfig>,
    server: Arc<ServerConfig>,
}

impl PoolKeys {
    pub fn provision(dir: &Path, count: u8) -> Result<String> {
        if !(3..=31).contains(&count) {
            return Err(invalid("invalid_enrollment_size"));
        }
        let now = OffsetDateTime::now_utc();
        let name = ServerName::try_from(NAME).map_err(|_| invalid("invalid_pool_name"))?;
        identity::issue(now, |root, issuer| {
            identity::directory(dir)?;
            let mut pins = Vec::new();
            for i in 1..=count {
                let label = format!("server-{i}");
                pins.push(
                    identity::write_leaf(
                        &dir.join(&label),
                        root,
                        issuer,
                        now,
                        &label,
                        &name,
                        vec![ServerAuth, ClientAuth],
                    )?
                    .fingerprint()?,
                );
            }
            let enrollment = Enrollment {
                version: 1,
                issuer: fingerprint(root),
                pins,
            };
            let bytes = serde_json::to_vec(&enrollment)?;
            for i in 1..=count {
                identity::publish(&dir.join(format!("server-{i}")).join(FILE), &bytes)?;
            }
            Ok(enrollment.anchor())
        })
    }

    pub fn anchor(&self) -> String {
        self.enrollment.anchor()
    }

    pub fn count(&self) -> u8 {
        self.enrollment.pins.len() as u8
    }

    pub fn open(dir: &Path) -> Result<Self> {
        let dir = publication::directory(dir)?;
        let raw = publication::read(&dir.join(FILE), 4096)?;
        let enrollment: Enrollment =
            serde_json::from_slice(&raw).map_err(|_| invalid("invalid_enrollment"))?;
        let (root, key) = identity::read(&dir)?;
        let mut distinct = BTreeSet::new();
        if enrollment.version != 1
            || !(3..=31).contains(&enrollment.pins.len())
            || enrollment.issuer != fingerprint(&root)
            || !enrollment
                .pins
                .iter()
                .all(|p| digest(p) && distinct.insert(p))
            || serde_json::to_vec(&enrollment)? != raw
        {
            return Err(invalid("invalid_enrollment"));
        }
        let id = enrollment.id(&fingerprint(&key.cert[0]))?;
        let store = roots(root.clone())?;
        check_server(&key.cert[0], &store, UnixTime::now())?;
        let verify = verifier(store)?;
        verify
            .verify_client_cert(&key.cert[0], &[], UnixTime::now())
            .map_err(|_| invalid("invalid_pool_identity"))?;
        let key = Arc::new(SingleCertAndKey::from(key));
        Ok(Self {
            id,
            enrollment,
            client: connector(root, key.clone(), ALPN)?,
            server: listener(verify, key, ALPN)?,
        })
    }

    pub fn accept(&self, tcp: TcpStream) -> Result<(u8, Channel)> {
        let mut socket = Socket::new(tcp, Instant::now() + crate::party::TIMEOUT)?;
        let mut conn = ServerConnection::new(self.server.clone())
            .map_err(|_| invalid("invalid_pool_identity"))?;
        conn.complete_io(&mut socket)?;
        let sender = self.enrollment.peer(&conn)?;
        Ok((
            sender,
            Channel::new(StreamOwned::new(conn, socket), Peer::Membership),
        ))
    }

    pub fn connect(&self, tcp: TcpStream, end: Instant, destination: u8) -> Result<Channel> {
        let mut socket = Socket::new(tcp, end)?;
        let name = ServerName::try_from(NAME).map_err(|_| invalid("invalid_pool_name"))?;
        let mut conn = ClientConnection::new(self.client.clone(), name)
            .map_err(|_| invalid("invalid_pool_identity"))?;
        conn.complete_io(&mut socket)?;
        if self.enrollment.peer(&conn)? != destination {
            return Err(invalid("wrong_pool_server"));
        }
        Ok(Channel::new(
            StreamOwned::new(conn, socket),
            Peer::Membership,
        ))
    }
}
