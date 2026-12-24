use super::*;
use crate::frontier::world::handoff::quorum::{
    Certificates,
    certificates::{Subject, fingerprint},
    tests::Scratch,
    transport::tls::Tls,
};

fn index(label: &str) -> usize {
    ROLES.iter().position(|(name, _)| *name == label).unwrap()
}

#[test]
fn clock_checks_apply_to_live_approval_and_leave_historical_replay_deterministic() -> Result<()> {
    let root = Scratch::new();
    let cluster = "9".repeat(64);
    let dir = root.0.join("current");
    provision(&dir, &cluster, true)?;
    let server = Tls::load(&dir.join("a"), &cluster, Some(Member::A))?;
    let names = Names::new(&cluster)?;
    for age in [-91, 1] {
        let now = OffsetDateTime::now_utc() + Duration::days(age);
        let mut public = issue(now, |authority, signer| {
            names.write(
                index("renewed-steward"),
                &root.0.join(age.to_string()),
                authority,
                signer,
                now,
            )
        })?;
        public.anchor = fingerprint(&server.voters);
        let update = Update {
            subject: Subject::Steward,
            credential: Credential::Install(public),
        };
        assert_eq!(
            server.check_update(&update).unwrap_err().to_string(),
            "invalid_region_certificate"
        );
        let policy = Certificates::default().apply(&update, &mut None)?;
        assert!(policy.has_replacements());
    }
    Ok(())
}

#[test]
fn approving_one_leaf_confers_no_other_role_on_its_issuer() -> Result<()> {
    use super::super::{Endpoint, Socket};
    use crate::party::address;
    use rustls::{
        ClientConfig, ClientConnection, RootCertStore, crypto::aws_lc_rs, sign::SingleCertAndKey,
        version::TLS13,
    };
    use std::{
        net::{TcpListener, TcpStream},
        sync::Arc,
        thread,
        time::Instant,
    };

    let root = Scratch::new();
    let cluster = "d".repeat(64);
    let dir = root.0.join("original");
    provision(&dir, &cluster, true)?;
    let server = Tls::load(&dir.join("a"), &cluster, Some(Member::A))?;
    let names = Names::new(&cluster)?;
    let now = OffsetDateTime::now_utc();
    let mut public = issue(now, |authority, signer| {
        for (name, label) in [("other", "renewed-player-1"), ("admin", "steward")] {
            names.write(index(label), &root.0.join(name), authority, signer, now)?;
        }
        names.write(
            index("renewed-player-1"),
            &root.0.join("issued"),
            authority,
            signer,
            now,
        )
    })?;
    public.anchor = fingerprint(&server.voters);
    let update = Update {
        subject: Subject::One,
        credential: Credential::Install(public),
    };
    server.check_update(&update)?;
    let policy = Certificates::default().apply(&update, &mut None)?;
    let mut roots = RootCertStore::empty();
    roots.add(server.voters.clone()).unwrap();
    let listener = TcpListener::bind(address(0))?;
    let addr = listener.local_addr()?;
    for (name, reason) in [
        ("issued", None),
        ("other", Some("certificate_inactive")),
        ("admin", Some("invalid_region_certificate")),
    ] {
        let (_, leaf) = read(&root.0.join(name))?;
        let mut config =
            ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
                .with_protocol_versions(&[&TLS13])
                .unwrap()
                .with_root_certificates(roots.clone())
                .with_client_cert_resolver(Arc::new(SingleCertAndKey::from(leaf)));
        config.alpn_protocols = vec![b"taktvale-input/1".to_vec()];
        let mut caller =
            ClientConnection::new(Arc::new(config), names.voter(Member::A, true)).unwrap();
        thread::scope(|scope| -> Result<()> {
            let end = Instant::now() + std::time::Duration::from_secs(4);
            let mut tcp = Socket::new(TcpStream::connect(addr)?, end)?;
            let client = scope.spawn(move || caller.complete_io(&mut tcp));
            let incoming = Socket::new(listener.accept()?.0, end)?;
            let result = server.accept_with(incoming, Endpoint::Client, Some(&policy));
            client.join().unwrap()?;
            assert_eq!(result.err().map(|e| e.to_string()).as_deref(), reason);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_base_leaf_cannot_return_as_a_replacement() -> Result<()> {
    let root = Scratch::new();
    let cluster = "8".repeat(64);
    let dir = root.0.join("base");
    provision(&dir, &cluster, true)?;
    let server = Tls::load(&dir.join("a"), &cluster, Some(Member::A))?;
    let (issuer, cert) = read(&dir.join("steward"))?;
    let update = Update {
        subject: Subject::Steward,
        credential: Credential::Install(Public {
            anchor: fingerprint(&issuer),
            issuer: hex(&issuer),
            leaf: hex(&cert.cert[0]),
        }),
    };
    assert_eq!(
        server.check_update(&update).unwrap_err().to_string(),
        "wrong_replacement_identity"
    );
    Ok(())
}
