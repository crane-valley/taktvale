//! A replacement has its own issuer. Never treat that issuer as authority
//! over an original identity, a different replacement or a voting peer.
use super::super::super::{
    Result,
    certificates::{Access, Certificates, Credential, Subject, Update, bytes, fingerprint},
    invalid,
};
use super::{Endpoint, Peer, Tls};
use rustls::{
    RootCertStore, ServerConfig,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, UnixTime},
    server::{NoServerSessionStorage, WebPkiClientVerifier, danger::ClientCertVerifier},
    sign::SingleCertAndKey,
    version::TLS13,
};
use std::sync::{Arc, Mutex};

pub(super) fn roots(root: CertificateDer<'_>) -> Result<RootCertStore> {
    let mut store = RootCertStore::empty();
    store
        .add(root)
        .map_err(|_| invalid("invalid_region_root"))?;
    Ok(store)
}

pub(super) fn verifier(roots: RootCertStore) -> Result<Arc<dyn ClientCertVerifier>> {
    WebPkiClientVerifier::builder_with_provider(
        Arc::new(roots),
        Arc::new(aws_lc_rs::default_provider()),
    )
    .build()
    .map_err(|_| invalid("invalid_region_root"))
}

pub(super) fn listener(
    verifier: Arc<dyn ClientCertVerifier>,
    key: Arc<SingleCertAndKey>,
    endpoint: Endpoint,
    managed: bool,
) -> Result<Arc<ServerConfig>> {
    let mut config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&TLS13])
        .map_err(|_| invalid("tls_configuration"))?
        .with_client_cert_verifier(verifier)
        .with_cert_resolver(key);
    config.send_tls13_tickets = 0;
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.max_early_data_size = 0;
    config.alpn_protocols = vec![endpoint.protocol(managed).to_vec()];
    Ok(Arc::new(config))
}

pub(super) struct Listeners {
    pub key: Arc<SingleCertAndKey>,
    pub original: Arc<dyn ClientCertVerifier>,
    pub voter: Arc<ServerConfig>,
    pub client: Arc<ServerConfig>,
    pub cache: Mutex<Option<(Arc<Certificates>, Arc<ServerConfig>)>>,
}

impl Tls {
    pub(in super::super) fn check_update(&self, update: &Update) -> Result<()> {
        let Credential::Install(public) = &update.credential else {
            return Ok(());
        };
        if public.anchor != fingerprint(&self.voters) {
            return Err(invalid("wrong_voter_trust"));
        }
        let leaf = CertificateDer::from(bytes(&public.leaf)?);
        let issuer = CertificateDer::from(bytes(&public.issuer)?);
        verifier(roots(issuer)?)?
            .verify_client_cert(&leaf, &[], UnixTime::now())
            .map_err(|_| invalid("invalid_region_certificate"))?;
        let (peer, renewed) = self.names.role(&leaf)?;
        if !renewed || peer.subject() != Some(update.subject) {
            return Err(invalid("wrong_replacement_identity"));
        }
        Ok(())
    }

    pub(super) fn client_listener(
        &self,
        listeners: &Listeners,
        policy: &Arc<Certificates>,
    ) -> Result<Arc<ServerConfig>> {
        let mut cache = listeners
            .cache
            .lock()
            .map_err(|_| invalid("restart_voter"))?;
        if let Some((prior, config)) = &*cache
            && Arc::ptr_eq(prior, policy)
        {
            return Ok(config.clone());
        }
        let mut store = roots(self.voters.clone())?;
        for subject in Subject::ALL {
            if let Access::Current { public, .. } = policy.get(subject) {
                store
                    .add(CertificateDer::from(bytes(&public.issuer)?))
                    .map_err(|_| invalid("invalid_region_root"))?;
            }
        }
        let config = if store.len() == 1 {
            listeners.client.clone()
        } else {
            listener(
                verifier(store)?,
                listeners.key.clone(),
                Endpoint::Client,
                self.epoch.is_some(),
            )?
        };
        *cache = Some((policy.clone(), config.clone()));
        Ok(config)
    }
}

impl Listeners {
    pub fn authorize(
        &self,
        policy: &Certificates,
        peer: Peer,
        renewed: bool,
        leaf: &CertificateDer<'_>,
    ) -> Result<()> {
        let subject = peer.subject().ok_or_else(|| invalid("wrong_region_role"))?;
        match policy.get(subject) {
            Access::Original if !renewed && !policy.has_replacements() => Ok(()),
            Access::Original if !renewed => {
                // The handshake may have trusted several issuers. This role
                // still requires the original issuer alone.
                self.original
                    .verify_client_cert(leaf, &[], UnixTime::now())
                    .map_err(|_| invalid("invalid_region_certificate"))?;
                Ok(())
            }
            Access::Current {
                fingerprint: pin, ..
            } if renewed && *pin == fingerprint(leaf) => Ok(()),
            _ => Err(invalid("certificate_inactive")),
        }
    }
}
