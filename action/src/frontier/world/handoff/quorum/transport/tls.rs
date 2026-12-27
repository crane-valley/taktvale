//! TLS 1.3 with a private trust root, mandatory client authentication and
//! separate application protocols for voting and input.
mod authorization;
pub(super) mod distribution;
pub(super) mod membership;
use super::{
    super::certificates::{Public, bytes},
    voters::Epoch,
};
use super::{
    Certificates, Channel, Endpoint, Member, Peer, Result, Socket, Wire, identity, invalid,
};
use authorization::{Listeners, listener, roots, verifier};
#[cfg(test)]
use rustls::RootCertStore;
use rustls::{
    ClientConfig, ClientConnection, CommonState, ServerConnection, StreamOwned,
    client::{Resumption, verify_server_cert_signed_by_trust_anchor},
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, UnixTime},
    server::ParsedCertificate,
    sign::SingleCertAndKey,
    version::TLS13,
};
use std::{path::Path, sync::Arc};

impl Endpoint {
    fn protocol(self, managed: bool) -> &'static [u8] {
        match (self, managed) {
            (Self::Voter, false) => b"taktvale-voter/1",
            (Self::Client, false) => b"taktvale-input/1",
            (Self::Voter, true) => b"taktvale-voter/2",
            (Self::Client, true) => b"taktvale-input/2",
        }
    }
}

fn check_server(
    leaf: &CertificateDer<'_>,
    store: &rustls::RootCertStore,
    now: UnixTime,
) -> Result<()> {
    let parsed = ParsedCertificate::try_from(leaf).map_err(|_| invalid("invalid_identity"))?;
    verify_server_cert_signed_by_trust_anchor(
        &parsed,
        store,
        &[],
        now,
        aws_lc_rs::default_provider()
            .signature_verification_algorithms
            .all,
    )
    .map_err(|_| invalid("invalid_voter_certificate"))
}

pub(super) fn validate_issued_voter(
    cluster: &str,
    member: Member,
    pair: &Public,
    now: UnixTime,
) -> Result<()> {
    let names = identity::Names::new(cluster)?;
    let root = CertificateDer::from(bytes(&pair.issuer)?);
    let leaf = CertificateDer::from(bytes(&pair.leaf)?);
    let store = roots(root)?;
    check_server(&leaf, &store, now)?;
    verifier(store)?
        .verify_client_cert(&leaf, &[], now)
        .map_err(|_| invalid("invalid_region_certificate"))?;
    if names.role(&leaf)? != (Peer::PlayerVoter(member), true) {
        return Err(invalid("wrong_voter_certificate"));
    }
    Ok(())
}

fn connector(
    root: CertificateDer<'_>,
    key: Arc<SingleCertAndKey>,
    protocol: &[u8],
) -> Result<Arc<ClientConfig>> {
    let mut client = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&TLS13])
        .map_err(|_| invalid("tls_configuration"))?
        .with_root_certificates(roots(root)?)
        .with_client_cert_resolver(key);
    client.resumption = Resumption::disabled();
    client.enable_early_data = false;
    // The configured name is still checked. It need not disclose the cluster in SNI.
    client.enable_sni = false;
    client.alpn_protocols = vec![protocol.to_vec()];
    Ok(Arc::new(client))
}

pub(in super::super) struct Tls {
    epoch: Option<Arc<Epoch>>,
    alternatives: [Option<Arc<ClientConfig>>; 3],
    names: identity::Names,
    pub(super) local: Peer,
    connector: Arc<ClientConfig>,
    pub(super) renewed: bool,
    pub(super) voters: CertificateDer<'static>,
    listeners: Option<Listeners>,
}

impl Tls {
    pub(super) fn load(dir: &Path, cluster: &str, member: Option<Member>) -> Result<Self> {
        Self::build(dir, cluster, member, None)
    }

    pub(super) fn build(
        dir: &Path,
        cluster: &str,
        member: Option<Member>,
        epoch: Option<Arc<Epoch>>,
    ) -> Result<Self> {
        let names = identity::Names::new(cluster)?;
        let (root, cert) = identity::read(dir)?;
        let local_roots = roots(root.clone())?;
        let leaf = &cert.cert[0];
        let now = UnixTime::now();
        verifier(local_roots.clone())?
            .verify_client_cert(leaf, &[], now)
            .map_err(|_| invalid("invalid_region_certificate"))?;
        let (local, renewed) = names.role(leaf)?;
        if local.member() != member {
            return Err(invalid("wrong_region_role"));
        }
        if let Some(id) = member {
            check_server(leaf, &local_roots, now)?;
            if let Some(epoch) = &epoch {
                epoch.trust.check(id, renewed, leaf)?;
            } else if renewed {
                return Err(invalid("voter_trust_required"));
            }
        }
        let voters = if renewed {
            identity::voters(dir)?
        } else {
            root
        };
        let endpoint = if member.is_some() {
            Endpoint::Voter
        } else {
            Endpoint::Client
        };
        let key = Arc::new(SingleCertAndKey::from(cert));
        let client = connector(
            voters.clone(),
            key.clone(),
            endpoint.protocol(epoch.is_some()),
        )?;
        let mut alternatives = std::array::from_fn(|_| None);
        let mut peers = roots(voters.clone())?;
        if let Some(epoch) = &epoch {
            if !local.players() || !epoch.trust.matches(cluster, &voters) {
                return Err(invalid("wrong_voter_trust"));
            }
            for id in [Member::A, Member::B, Member::C] {
                if let Some(issuer) = epoch.trust.issuer(id)? {
                    alternatives[id as usize] = Some(connector(
                        issuer.clone(),
                        key.clone(),
                        endpoint.protocol(true),
                    )?);
                    peers
                        .add(issuer)
                        .map_err(|_| invalid("invalid_region_root"))?;
                }
            }
        }
        let listeners = if member.is_some() {
            let original = verifier(roots(voters.clone())?)?;
            Some(Listeners {
                voter: listener(
                    verifier(peers)?,
                    key.clone(),
                    Endpoint::Voter.protocol(epoch.is_some()),
                )?,
                client: listener(
                    original.clone(),
                    key.clone(),
                    Endpoint::Client.protocol(epoch.is_some()),
                )?,
                key,
                original,
                cache: Default::default(),
            })
        } else {
            None
        };
        Ok(Self {
            names,
            local,
            renewed,
            voters,
            epoch,
            alternatives,
            connector: client,
            listeners,
        })
    }

    pub(super) fn players(&self) -> bool {
        self.local.players()
    }

    fn authenticate<'a>(
        &self,
        conn: &'a CommonState,
        endpoint: Endpoint,
    ) -> Result<(Peer, bool, &'a CertificateDer<'a>)> {
        if conn.is_handshaking()
            || conn.alpn_protocol() != Some(endpoint.protocol(self.epoch.is_some()))
        {
            return Err(invalid("wrong_region_protocol"));
        }
        let leaf = conn
            .peer_certificates()
            .and_then(|chain| chain.first())
            .ok_or_else(|| invalid("missing_region_certificate"))?;
        let (peer, renewed) = self.names.role(leaf)?;
        if peer.players() != self.players() {
            return Err(invalid("wrong_region_profile"));
        }
        Ok((peer, renewed, leaf))
    }

    pub(super) fn connect(&self, mut socket: Socket, target: Member) -> Result<Channel> {
        let expected = match &self.epoch {
            Some(epoch) if epoch.trust.replacement(target)? => self.names.replacement(target),
            _ => self.names.voter(target, self.players()),
        };
        let config = self.alternatives[target as usize]
            .as_ref()
            .unwrap_or(&self.connector);
        let mut conn = ClientConnection::new(config.clone(), expected)
            .map_err(|_| invalid("invalid_region_route"))?;
        conn.complete_io(&mut socket)?;
        let role = if self.listeners.is_some() {
            Endpoint::Voter
        } else {
            Endpoint::Client
        };
        let (peer, renewed, leaf) = self.authenticate(&conn, role)?;
        if let Some(epoch) = &self.epoch {
            epoch.trust.check(target, renewed, leaf)?;
        }
        if peer.member() != Some(target) {
            return Err(invalid("wrong_voter_certificate"));
        }
        let mut channel = Channel::new(StreamOwned::new(conn, socket), peer);
        channel.epoch = self.epoch.clone();
        Ok(channel)
    }

    pub(super) fn accept(&self, socket: Socket, endpoint: Endpoint) -> Result<Channel> {
        self.accept_with(socket, endpoint, None)
    }

    pub(super) fn accept_with(
        &self,
        mut socket: Socket,
        endpoint: Endpoint,
        policy: Option<&Arc<Certificates>>,
    ) -> Result<Channel> {
        let listeners = self
            .listeners
            .as_ref()
            .ok_or_else(|| invalid("voter_required"))?;
        let config = match (endpoint, policy) {
            (Endpoint::Voter, _) => listeners.voter.clone(),
            (Endpoint::Client, Some(current)) => self.client_listener(listeners, current)?,
            (Endpoint::Client, None) => listeners.client.clone(),
        };
        let mut conn =
            ServerConnection::new(config).map_err(|_| invalid("invalid_region_listener"))?;
        conn.complete_io(&mut socket)?;
        let (peer, renewed, leaf) = self.authenticate(&conn, endpoint)?;
        if peer.member().is_some() != (endpoint == Endpoint::Voter) {
            return Err(invalid("wrong_region_role"));
        }
        if let (Some(epoch), Some(id)) = (&self.epoch, peer.member()) {
            epoch.trust.check(id, renewed, leaf)?;
            if !renewed {
                listeners
                    .original
                    .verify_client_cert(leaf, &[], UnixTime::now())
                    .map_err(|_| invalid("wrong_voter_certificate"))?;
            }
        } else if let Some(current) = policy {
            listeners.authorize(current, peer, renewed, leaf)?;
        } else if renewed {
            return Err(invalid("certificate_inactive"));
        }
        let mut channel = Channel::new(StreamOwned::new(conn, socket), peer);
        channel.epoch = self.epoch.clone();
        Ok(channel)
    }
}

impl Wire for StreamOwned<ClientConnection, Socket> {
    fn socket(&mut self) -> &mut Socket {
        &mut self.sock
    }
}

impl Wire for StreamOwned<ServerConnection, Socket> {
    fn socket(&mut self) -> &mut Socket {
        &mut self.sock
    }
    fn finish(&mut self) {
        self.conn.send_close_notify();
    }
}

#[cfg(test)]
mod region_tls {
    use super::super::super::tests::Scratch;
    use super::*;
    use crate::party::address;
    use std::{
        net::{TcpListener, TcpStream},
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn validity_is_checked_before_serving() {
        let scratch = Scratch::new();
        let cluster = "f".repeat(64);
        for offset in [-91, 1] {
            let dir = scratch.0.join(offset.to_string());
            let date = time::OffsetDateTime::now_utc() + time::Duration::days(offset);
            identity::provision_at(&dir, &cluster, false, date).unwrap();
            assert!(Tls::load(&dir.join("c"), &cluster, Some(Member::C)).is_err());
            assert!(Tls::load(&dir.join("client-2"), &cluster, None).is_err());
        }
    }

    // Exercise the server independently of the normal sender's role checks.
    fn rejected(server: &Tls, config: &ClientConfig, endpoint: Endpoint) -> String {
        let listener = TcpListener::bind(address(0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let mut conn = ClientConnection::new(
            Arc::new(config.clone()),
            server.names.voter(Member::A, server.players()),
        )
        .unwrap();
        thread::scope(|scope| {
            let caller = scope.spawn(move || {
                let mut tcp = TcpStream::connect(addr).unwrap();
                crate::party::configure(&tcp).unwrap();
                let _ = conn.complete_io(&mut tcp);
            });
            let socket = Socket::new(
                listener.accept().unwrap().0,
                Instant::now() + Duration::from_secs(3),
            )
            .unwrap();
            let error = server
                .accept(socket, endpoint)
                .err()
                .expect("unexpected client admission");
            caller.join().unwrap();
            error.to_string()
        })
    }

    #[test]
    fn matching_application_protocol_cannot_replace_a_role_or_a_certificate() {
        let scratch = Scratch::new();
        let dir = scratch.0.join("keys");
        let cluster = "5".repeat(64);
        identity::provision(&dir, &cluster, false).unwrap();
        let server = Tls::load(&dir.join("a"), &cluster, Some(Member::A)).unwrap();
        let mut peer = Tls::load(&dir.join("b"), &cluster, Some(Member::B)).unwrap();
        let mut client = Tls::load(&dir.join("client-1"), &cluster, None).unwrap();
        std::mem::swap(
            &mut Arc::make_mut(&mut peer.connector).alpn_protocols,
            &mut Arc::make_mut(&mut client.connector).alpn_protocols,
        );
        assert_eq!(
            rejected(&server, &peer.connector, Endpoint::Client),
            "wrong_region_role"
        );
        assert_eq!(
            rejected(&server, &client.connector, Endpoint::Voter),
            "wrong_region_role"
        );
        Arc::make_mut(&mut client.connector).alpn_protocols.clear();
        assert_eq!(
            rejected(&server, &client.connector, Endpoint::Client),
            "wrong_region_protocol"
        );

        let (root, _) = identity::read(&dir.join("a")).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(root).unwrap();
        let mut anonymous =
            ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
                .with_protocol_versions(&[&TLS13])
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth();
        for role in [Endpoint::Voter, Endpoint::Client] {
            anonymous.alpn_protocols = vec![role.protocol(false).to_vec()];
            rejected(&server, &anonymous, role);
        }
    }
}
