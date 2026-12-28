//! Offline provisioning for one bounded cluster. The issuer key never goes on disk.
use super::super::certificates::{Credential, Public, Update};
use super::{Member, Peer, Result, invalid};
use crate::publication;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::{
    client::verify_server_name,
    crypto::aws_lc_rs::sign::any_supported_type,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName},
    server::ParsedCertificate,
    sign::CertifiedKey,
};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

#[cfg(test)]
mod region_tls;

const KEY: &str = "region-key.pk8";
const CERT: &str = "identity.der";
const ROOT: &str = "authority.der";
const VOTERS: &str = "voters.der";
const ORIGINAL: usize = 13;
const ROLES: [(&str, Peer); ORIGINAL + 8] = [
    ("a", Peer::Voter(Member::A)),
    ("b", Peer::Voter(Member::B)),
    ("c", Peer::Voter(Member::C)),
    ("client-1", Peer::Controller),
    ("client-2", Peer::Controller),
    ("players-a", Peer::PlayerVoter(Member::A)),
    ("players-b", Peer::PlayerVoter(Member::B)),
    ("players-c", Peer::PlayerVoter(Member::C)),
    ("steward", Peer::Steward),
    ("player-1", Peer::Player(0)),
    ("player-2", Peer::Player(1)),
    ("player-3", Peer::Player(2)),
    ("player-4", Peer::Player(3)),
    ("renewed-player-1", Peer::Player(0)),
    ("renewed-player-2", Peer::Player(1)),
    ("renewed-player-3", Peer::Player(2)),
    ("renewed-player-4", Peer::Player(3)),
    ("renewed-steward", Peer::Steward),
    ("renewed-a", Peer::PlayerVoter(Member::A)),
    ("renewed-b", Peer::PlayerVoter(Member::B)),
    ("renewed-c", Peer::PlayerVoter(Member::C)),
];

pub(super) struct Names(Vec<ServerName<'static>>);

impl Names {
    pub fn new(cluster: &str) -> Result<Self> {
        if !super::super::digest(cluster) {
            return Err(invalid("invalid_cluster"));
        }
        let (left, right) = cluster.split_at(32);
        ROLES
            .iter()
            .map(|(label, _)| {
                ServerName::try_from(format!("{label}.{left}.{right}.region.invalid"))
                    .map_err(|_| invalid("invalid_region_name"))
            })
            .collect::<Result<_>>()
            .map(Self)
    }

    pub fn voter(&self, member: Member, players: bool) -> ServerName<'static> {
        let index = ROLES
            .iter()
            .position(|(_, peer)| peer.member() == Some(member) && peer.players() == players)
            .expect("each profile has three voters");
        self.0[index].clone()
    }

    pub fn replacement(&self, member: Member) -> ServerName<'static> {
        let index = (ORIGINAL..ROLES.len())
            .find(|&i| ROLES[i].1.member() == Some(member))
            .expect("three replacement voter names");
        self.0[index].clone()
    }

    // Called only on a chain-verified leaf. An ambiguous SAN must never give
    // a single process two voter identities or access to both listeners.
    pub fn role(&self, leaf: &CertificateDer<'_>) -> Result<(Peer, bool)> {
        let parsed = ParsedCertificate::try_from(leaf).map_err(|_| invalid("invalid_identity"))?;
        let mut roles = self
            .0
            .iter()
            .enumerate()
            .filter(|(_, name)| verify_server_name(&parsed, name).is_ok());
        let Some((index, _)) = roles.next() else {
            return Err(invalid("wrong_region_identity"));
        };
        if roles.next().is_some() {
            return Err(invalid("ambiguous_region_identity"));
        }
        Ok((ROLES[index].1, index >= ORIGINAL))
    }
}

pub(super) fn directory(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    fs::create_dir(dir)
}

pub(super) fn publish(path: &Path, data: &[u8]) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

pub(super) fn provision(dir: &Path, cluster: &str, players: bool) -> Result<()> {
    provision_at(dir, cluster, players, OffsetDateTime::now_utc())
}

pub(super) fn provision_at(
    dir: &Path,
    cluster: &str,
    players: bool,
    now: OffsetDateTime,
) -> Result<()> {
    let names = Names::new(cluster)?;
    issue(now, |root, issuer| {
        directory(dir)?;
        for (index, &(label, peer)) in ROLES[..ORIGINAL].iter().enumerate() {
            if peer.players() != players {
                continue;
            }
            let identity = dir.join(label.strip_prefix("players-").unwrap_or(label));
            names.write(index, &identity, root, issuer, now)?;
        }
        Ok(())
    })
}

pub(super) fn issue<T>(
    now: OffsetDateTime,
    write: impl FnOnce(&[u8], &Issuer<'_, &KeyPair>) -> Result<T>,
) -> Result<T> {
    let mut ca = CertificateParams::default();
    ca.distinguished_name
        .push(DnType::CommonName, "Taktvale regional issuer");
    ca.not_before = now - Duration::minutes(5);
    ca.not_after = now + Duration::days(90);
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let generation_error = |_| invalid("identity_generation_failed");
    let issuer_key = Zeroizing::new(KeyPair::generate().map_err(generation_error)?);
    let root = ca.self_signed(&*issuer_key).map_err(generation_error)?;
    let issuer = Issuer::new(ca, &*issuer_key);

    write(root.der(), &issuer)
}

impl Names {
    fn write(
        &self,
        index: usize,
        dir: &Path,
        root: &[u8],
        issuer: &Issuer<'_, &KeyPair>,
        now: OffsetDateTime,
    ) -> Result<Public> {
        let (label, peer) = ROLES[index];
        let mut usage = vec![ExtendedKeyUsagePurpose::ClientAuth];
        if peer.member().is_some() {
            usage.push(ExtendedKeyUsagePurpose::ServerAuth);
        }
        write_leaf(dir, root, issuer, now, label, &self.0[index], usage)
    }
}

pub(super) fn write_leaf(
    dir: &Path,
    root: &[u8],
    issuer: &Issuer<'_, &KeyPair>,
    now: OffsetDateTime,
    label: &str,
    name: &ServerName<'_>,
    usage: Vec<ExtendedKeyUsagePurpose>,
) -> Result<Public> {
    let generation_error = |_| invalid("identity_generation_failed");
    let mut params =
        CertificateParams::new(vec![name.to_str().into_owned()]).map_err(generation_error)?;
    params.distinguished_name.push(DnType::CommonName, label);
    params.not_before = now - Duration::minutes(5);
    params.not_after = now + Duration::days(90);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = usage;
    let key = Zeroizing::new(KeyPair::generate().map_err(generation_error)?);
    let cert = params.signed_by(&*key, issuer).map_err(generation_error)?;
    let public = Public {
        anchor: super::super::certificates::fingerprint(root),
        issuer: hex(root),
        leaf: hex(cert.der()),
    };
    public.fingerprint()?;
    directory(dir)?;
    publish(&dir.join(ROOT), root)?;
    publish(&dir.join(CERT), cert.der())?;
    publish(&dir.join(KEY), key.serialized_der())?;
    Ok(public)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("format into a string");
    }
    out
}

pub(super) fn voters(dir: &Path) -> Result<CertificateDer<'static>> {
    Ok(publication::read(&publication::directory(dir)?.join(VOTERS), 4096)?.into())
}

pub(super) fn anchor(trusted: &Path) -> Result<Vec<u8>> {
    let anchor = publication::read(&publication::directory(trusted)?.join(ROOT), 4096)?;
    let mut store = rustls::RootCertStore::empty();
    store
        .add(CertificateDer::from(anchor.as_slice()))
        .map_err(|_| invalid("invalid_region_root"))?;
    Ok(anchor)
}

pub(super) fn renew(dir: &Path, cluster: &str, subject: &str, trusted: &Path) -> Result<Value> {
    let names = Names::new(cluster)?;
    let index = (ORIGINAL..ROLES.len())
        .find(|&i| ROLES[i].0.strip_prefix("renewed-") == Some(subject))
        .ok_or_else(|| invalid("invalid_subject"))?;
    let voters = anchor(trusted)?;
    let now = OffsetDateTime::now_utc();
    let mut public = issue(now, |root, issuer| {
        names.write(index, dir, root, issuer, now)
    })?;
    publish(&dir.join(VOTERS), &voters)?;
    public.anchor = super::super::certificates::fingerprint(&voters);
    let fingerprint = public.fingerprint()?;
    let peer = ROLES[index].1;
    if let Some(member) = peer.member() {
        return Ok(json!({"version":1,"cluster":cluster,"valid_days":90,
            "member":member,"fingerprint":fingerprint,"pair":public}));
    }
    let update = Update {
        subject: peer.subject().ok_or_else(|| invalid("invalid_subject"))?,
        credential: Credential::Install(public),
    };
    Ok(json!({"version":1, "cluster":cluster, "valid_days":90,
        "fingerprint":fingerprint, "update":update}))
}

pub(super) fn read(dir: &Path) -> Result<(CertificateDer<'static>, CertifiedKey)> {
    let dir = publication::directory(dir)?;
    let key_path = dir.join(KEY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [&dir, &key_path] {
            if fs::symlink_metadata(path)?.permissions().mode() & 0o077 != 0 {
                return Err(invalid("private_region_identity_required"));
            }
        }
    }
    let root = publication::read(&dir.join(ROOT), 4096)?.into();
    let leaf = publication::read(&dir.join(CERT), 4096)?.into();
    let bytes = Zeroizing::new(publication::read(&key_path, 4096)?);
    let der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(bytes.as_slice()));
    let key = any_supported_type(&der).map_err(|_| invalid("invalid_region_key"))?;
    let cert = CertifiedKey::new(vec![leaf], key);
    cert.keys_match()
        .map_err(|_| invalid("region_key_mismatch"))?;
    Ok((root, cert))
}
