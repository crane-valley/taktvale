//! TLS 1.3 with a private trust root, mandatory client authentication and
//! separate application protocols for voting and input.
use super::{Channel, Endpoint, Member, Peer, Result, Socket, Wire, identity, invalid};
use rustls::{
    ClientConfig, ClientConnection, CommonState, RootCertStore, ServerConfig, ServerConnection,
    StreamOwned,
    client::{Resumption, verify_server_cert_signed_by_trust_anchor},
    crypto::aws_lc_rs,
    pki_types::UnixTime,
    server::{NoServerSessionStorage, ParsedCertificate, WebPkiClientVerifier},
    sign::SingleCertAndKey,
    version::TLS13,
};
use std::{path::Path, sync::Arc};

impl Endpoint {
    fn protocol(self) -> &'static [u8] {
        match self {
            Self::Voter => b"taktvale-voter/1",
            Self::Client => b"taktvale-input/1",
        }
    }
}

pub(in super::super) struct Tls {
    names: identity::Names,
    pub(super) local: Peer,
    connector: Arc<ClientConfig>,
    listeners: Option<[Arc<ServerConfig>; 2]>,
}

impl Tls {
    pub(super) fn load(dir: &Path, cluster: &str, member: Option<Member>) -> Result<Self> {
        let names = identity::Names::new(cluster)?;
        let (root, cert) = identity::read(dir)?;
        let provider = Arc::new(aws_lc_rs::default_provider());
        let mut roots = RootCertStore::empty();
        roots
            .add(root)
            .map_err(|_| invalid("invalid_region_root"))?;
        let roots = Arc::new(roots);
        let verifier = WebPkiClientVerifier::builder_with_provider(roots.clone(), provider.clone())
            .build()
            .map_err(|_| invalid("invalid_region_root"))?;
        let leaf = &cert.cert[0];
        let now = UnixTime::now();
        verifier
            .verify_client_cert(leaf, &[], now)
            .map_err(|_| invalid("invalid_region_certificate"))?;
        let local = names.role(leaf)?;
        if local.member() != member {
            return Err(invalid("wrong_region_role"));
        }
        if member.is_some() {
            let parsed =
                ParsedCertificate::try_from(leaf).map_err(|_| invalid("invalid_identity"))?;
            verify_server_cert_signed_by_trust_anchor(
                &parsed,
                &roots,
                &[],
                now,
                provider.signature_verification_algorithms.all,
            )
            .map_err(|_| invalid("invalid_voter_certificate"))?;
        }

        let key = Arc::new(SingleCertAndKey::from(cert));
        let mut client = ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&TLS13])
            .map_err(|_| invalid("tls_configuration"))?
            .with_root_certificates(roots)
            .with_client_cert_resolver(key.clone());
        client.resumption = Resumption::disabled();
        client.enable_early_data = false;
        // The configured name is still checked. It need not disclose the cluster in SNI.
        client.enable_sni = false;
        let endpoint = if member.is_some() {
            Endpoint::Voter
        } else {
            Endpoint::Client
        };
        client.alpn_protocols = vec![endpoint.protocol().to_vec()];
        let listeners = if member.is_some() {
            let mut server = ServerConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&TLS13])
                .map_err(|_| invalid("tls_configuration"))?
                .with_client_cert_verifier(verifier)
                .with_cert_resolver(key);
            server.send_tls13_tickets = 0;
            server.session_storage = Arc::new(NoServerSessionStorage {});
            server.max_early_data_size = 0;
            Some([Endpoint::Voter, Endpoint::Client].map(|role| {
                let mut config = server.clone();
                config.alpn_protocols = vec![role.protocol().to_vec()];
                Arc::new(config)
            }))
        } else {
            None
        };
        Ok(Self {
            names,
            local,
            connector: Arc::new(client),
            listeners,
        })
    }

    pub(super) fn players(&self) -> bool {
        self.local.players()
    }

    fn authenticate(&self, conn: &CommonState, endpoint: Endpoint) -> Result<Peer> {
        if conn.is_handshaking() || conn.alpn_protocol() != Some(endpoint.protocol()) {
            return Err(invalid("wrong_region_protocol"));
        }
        let leaf = conn
            .peer_certificates()
            .and_then(|chain| chain.first())
            .ok_or_else(|| invalid("missing_region_certificate"))?;
        let peer = self.names.role(leaf)?;
        if peer.players() != self.players() {
            return Err(invalid("wrong_region_profile"));
        }
        Ok(peer)
    }

    pub(super) fn connect(&self, mut socket: Socket, target: Member) -> Result<Channel> {
        let mut conn = ClientConnection::new(
            self.connector.clone(),
            self.names.voter(target, self.players()),
        )
        .map_err(|_| invalid("invalid_region_route"))?;
        conn.complete_io(&mut socket)?;
        let role = if self.listeners.is_some() {
            Endpoint::Voter
        } else {
            Endpoint::Client
        };
        let peer = self.authenticate(&conn, role)?;
        if peer.member() != Some(target) {
            return Err(invalid("wrong_voter_certificate"));
        }
        Ok(Channel::new(StreamOwned::new(conn, socket), peer))
    }

    pub(super) fn accept(&self, mut socket: Socket, endpoint: Endpoint) -> Result<Channel> {
        let [voter, client] = self
            .listeners
            .as_ref()
            .ok_or_else(|| invalid("voter_required"))?;
        let config = match endpoint {
            Endpoint::Voter => voter,
            Endpoint::Client => client,
        };
        let mut conn = ServerConnection::new(config.clone())
            .map_err(|_| invalid("invalid_region_listener"))?;
        conn.complete_io(&mut socket)?;
        let peer = self.authenticate(&conn, endpoint)?;
        if peer.member().is_some() != (endpoint == Endpoint::Voter) {
            return Err(invalid("wrong_region_role"));
        }
        Ok(Channel::new(StreamOwned::new(conn, socket), peer))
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
            anonymous.alpn_protocols = vec![role.protocol().to_vec()];
            rejected(&server, &anonymous, role);
        }
    }
}
