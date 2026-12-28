//! One issuer per room. Only the role-specific directory travels to that peer.
use super::{Game, invalid};
use crate::publication;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    client::Resumption,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName},
    server::WebPkiClientVerifier,
    version::TLS13,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::Arc,
};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

const ACCOUNTS: [&str; 6] = [
    "host", "relay", "player-1", "player-2", "player-3", "player-4",
];
const OBSERVERS: [&str; 4] = ["observer-1", "observer-2", "observer-3", "observer-4"];
pub(super) const HOST: usize = 0;
pub(super) const RELAY: usize = 1;
const PROTOCOLS: [&[u8]; 2] = [b"taktvale-game/1", b"taktvale-relay/1"];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    version: u8,
    game: Game,
    seats: u8,
    issuer: Vec<u8>,
    members: Vec<Vec<u8>>,
}

pub(super) struct Identity {
    room: Room,
    role: usize,
    binding: [u8; 32],
    pub server: Option<Arc<ServerConfig>>,
    pub client: Option<Arc<ClientConfig>>,
}

impl Room {
    // The index of the pinned certificate is also the route plus one.
    // Version 1 ends after the players. Version 2 appends one reader per seat.
    fn roles(&self) -> impl Iterator<Item = &'static str> {
        let n = usize::from(self.seats);
        ACCOUNTS[..2 + n]
            .iter()
            .chain(&OBSERVERS[..if self.version == 2 { n } else { 0 }])
            .copied()
    }
}

pub(super) fn provision(game: Game, seats: u8, root: &Path, observers: bool) -> io::Result<()> {
    game.validate(seats)?;
    let now = OffsetDateTime::now_utc();
    let failure = |_| invalid("Room certificate generation failed");
    let lifetime = |params: &mut CertificateParams| {
        params.not_before = now - Duration::minutes(5);
        params.not_after = now + Duration::days(7);
    };
    let mut params = CertificateParams::default();
    lifetime(&mut params);
    params
        .distinguished_name
        .push(DnType::CommonName, "Taktvale play room");
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let authority = Zeroizing::new(KeyPair::generate().map_err(failure)?);
    let mut room = Room {
        version: if observers { 2 } else { 1 },
        game,
        seats,
        issuer: params
            .self_signed(&*authority)
            .map_err(failure)?
            .der()
            .to_vec(),
        members: Vec::new(),
    };
    let signer = Issuer::new(params, &*authority);
    let mut keys = Vec::new();
    let roles = room.roles().collect::<Vec<_>>();
    for (index, &label) in roles.iter().enumerate() {
        let mut cert = CertificateParams::new(vec![name(label)]).map_err(failure)?;
        lifetime(&mut cert);
        cert.distinguished_name.push(DnType::CommonName, label);
        cert.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        if index != RELAY {
            cert.extended_key_usages
                .push(ExtendedKeyUsagePurpose::ClientAuth);
        }
        if index <= RELAY {
            cert.extended_key_usages
                .push(ExtendedKeyUsagePurpose::ServerAuth);
        }
        let key = Zeroizing::new(KeyPair::generate().map_err(failure)?);
        room.members.push(
            cert.signed_by(&*key, &signer)
                .map_err(failure)?
                .der()
                .to_vec(),
        );
        keys.push(key);
    }
    create(root)?;
    let public = serde_json::to_vec(&room)?;
    for (label, key) in roles.iter().zip(&keys) {
        let dir = root.join(label);
        create(&dir)?;
        publish(&dir.join("role"), label.as_bytes())?;
        publish(&dir.join("room.json"), &public)?;
        publish(&dir.join("key.pk8"), key.serialized_der())?;
    }
    Ok(())
}

fn name(label: &str) -> String {
    format!("{label}.play.invalid")
}

fn create(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    fs::create_dir(dir)
}

fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

impl Identity {
    pub fn read(dir: &Path) -> io::Result<Arc<Self>> {
        let dir = publication::directory(dir)?;
        let room: Room =
            serde_json::from_slice(&publication::read(&dir.join("room.json"), 32768)?)?;
        room.game.validate(room.seats)?;
        let label = publication::read(&dir.join("role"), 16)?;
        let role = room
            .roles()
            .position(|s| s.as_bytes() == label)
            .ok_or_else(|| invalid("Unknown play identity"))?;
        if !matches!(room.version, 1 | 2)
            || room.members.len() != room.roles().count()
            || role >= room.members.len()
            || room.members.iter().enumerate().any(|(i, leaf)| {
                leaf.is_empty() || leaf.len() > 2048 || room.members[..i].contains(leaf)
            })
        {
            return Err(invalid("Invalid play roster"));
        }
        let mut digest = Sha256::new();
        digest.update(b"taktvale/online/v1");
        digest.update(env!("ACTION_SOURCE").as_bytes());
        digest.update(serde_json::to_vec(&room)?);
        let binding = digest.finalize().into();
        let bad = |_| invalid("Invalid play identity or certificate");
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(room.issuer.as_slice()))
            .map_err(bad)?;
        let cert = || vec![CertificateDer::from(room.members[role].clone())];
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(publication::read(
            &dir.join("key.pk8"),
            4096,
        )?));
        let provider = Arc::new(aws_lc_rs::default_provider());
        let server = if role <= RELAY {
            let verifier = WebPkiClientVerifier::builder_with_provider(
                Arc::new(roots.clone()),
                provider.clone(),
            )
            .build()
            .map_err(|_| invalid("Invalid play issuer"))?;
            let mut config = ServerConfig::builder_with_provider(provider.clone())
                .with_protocol_versions(&[&TLS13])
                .map_err(bad)?
                .with_client_cert_verifier(verifier)
                .with_single_cert(cert(), key.clone_key())
                .map_err(bad)?;
            config.alpn_protocols = vec![PROTOCOLS[role].to_vec()];
            config.send_tls13_tickets = 0;
            config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
            Some(Arc::new(config))
        } else {
            None
        };
        let client = if role != RELAY {
            let mut config = ClientConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&TLS13])
                .map_err(bad)?
                .with_root_certificates(roots)
                .with_client_auth_cert(cert(), key)
                .map_err(bad)?;
            config.resumption = Resumption::disabled();
            Some(Arc::new(config))
        } else {
            None
        };
        Ok(Arc::new(Self {
            room,
            role,
            binding,
            server,
            client,
        }))
    }

    pub fn game(&self) -> Game {
        self.room.game
    }
    pub fn seats(&self) -> u8 {
        self.room.seats
    }
    pub fn require(&self, role: usize) -> io::Result<()> {
        if role != self.role {
            return Err(invalid("Use the identity for this role"));
        }
        Ok(())
    }
    pub fn routes(&self) -> u8 {
        (self.room.members.len() - 2) as u8
    }
    pub fn route(&self) -> io::Result<u8> {
        if self.role <= RELAY {
            return Err(invalid("Expected a player or observer identity"));
        }
        Ok((self.role - 1) as u8)
    }
    pub fn seat(&self) -> io::Result<u8> {
        let route = self.route()?;
        if route > self.seats() {
            return Err(invalid("Expected a player identity"));
        }
        Ok(route)
    }
    pub fn observer(&self) -> io::Result<u8> {
        let route = self.route()?;
        if route <= self.seats() {
            return Err(invalid("Expected an observer identity"));
        }
        Ok(route - self.seats())
    }
    pub fn client_config(
        &self,
        target: usize,
    ) -> io::Result<(Arc<ClientConfig>, ServerName<'static>)> {
        let mut config = self
            .client
            .as_deref()
            .ok_or_else(|| invalid("No client credentials"))?
            .clone();
        config.alpn_protocols = vec![PROTOCOLS[target].to_vec()];
        let dns =
            ServerName::try_from(name(ACCOUNTS[target])).map_err(|_| invalid("Bad server name"))?;
        Ok((Arc::new(config), dns))
    }

    // Match the verified leaf against our own original roster, never a peer's claim.
    pub fn peer(
        &self,
        certs: Option<&[CertificateDer<'_>]>,
        protocol: Option<&[u8]>,
        target: usize,
    ) -> io::Result<usize> {
        let Some([leaf]) = certs else {
            return Err(invalid("Expected a single room identity"));
        };
        if protocol != Some(PROTOCOLS[target]) {
            return Err(invalid("Unexpected room protocol"));
        }
        self.room
            .members
            .iter()
            .position(|der| der.as_slice() == leaf.as_ref())
            .ok_or_else(|| invalid("Unknown room member"))
    }

    pub fn hello(&self, route: u8) -> [u8; 33] {
        let mut msg = [0; 33];
        msg[0] = route;
        msg[1..].copy_from_slice(&self.binding);
        msg
    }
    pub fn admit(&self, member: usize, hello: [u8; 33]) -> io::Result<u8> {
        let route = hello[0];
        let host = member == HOST && self.role == RELAY;
        if route > self.routes()
            || (route == 0 && !host)
            || !host && member != 1 + usize::from(route)
            || self.hello(route) != hello
        {
            return Err(invalid("Wrong game, build or room route"));
        }
        Ok(route)
    }
}
