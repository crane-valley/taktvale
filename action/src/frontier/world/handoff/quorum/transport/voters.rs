//! Voter trust is an operator decision outside the electorate it protects.
//! Every participant must opt in to a protected local public trust directory.
use super::super::{
    certificates::{Public, bytes, fingerprint},
    digest,
};
use super::{Member, Peer, Result, identity, invalid, tls};
use crate::publication::{self, Files};
use rustls::pki_types::{CertificateDer, UnixTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

pub(super) mod distribution;
use distribution::{Binding, require_confirmation};

const FILE: &str = "voters.json";
const LIMIT: u64 = 32 << 10;
const MAX_KEYS: usize = 128;
const CONFIRMATION_MS: u64 = 15_000;

#[derive(Clone, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Authority {
    Original,
    Installed { slot: NonZeroU32, pair: Public },
    Revoked,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    version: u8,
    cluster: String,
    anchor: String,
    revision: u32,
    members: [Authority; 3],
    used: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mirror: Option<Binding>,
}

#[derive(Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Issued {
    version: u8,
    ok: bool,
    op: String,
    cluster: String,
    member: Member,
    fingerprint: String,
    pair: Public,
    valid_days: u32,
}

impl Manifest {
    fn parse(data: &[u8]) -> Result<Self> {
        let (file, seal): (Self, String) =
            serde_json::from_slice(data).map_err(|_| invalid("invalid_voter_trust"))?;
        let valid_format = match &file.mirror {
            None => file.version == 1,
            Some(binding) => file.version == 2 && binding.valid(),
        };
        if !valid_format
            || !digest(&file.cluster)
            || !digest(&file.anchor)
            || file.used.len() > MAX_KEYS
            || !file.used.iter().all(|pin| digest(pin))
            || seal != file.seal()
            || serde_json::to_vec(&(&file, seal))? != data
        {
            return Err(invalid("invalid_voter_trust"));
        }
        for role in &file.members {
            if let Authority::Installed { pair, .. } = role {
                bytes(&pair.issuer)?;
                if pair.anchor != file.anchor || !file.used.contains(&pair.fingerprint()?) {
                    return Err(invalid("invalid_voter_trust"));
                }
            }
        }
        Ok(file)
    }

    fn seal(&self) -> String {
        if self.mirror.is_some() {
            super::super::checksum(b"taktvale-voter-mirror-v2\0", self)
        } else {
            super::super::checksum(b"taktvale-voter-trust-v1\0", self)
        }
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let data = serde_json::to_vec(&(self, self.seal()))?;
        if data.len() as u64 > LIMIT {
            return Err(invalid("trust_limit"));
        }
        Ok(data)
    }

    fn persist(&self, store: &Files) -> Result<()> {
        store.publish(FILE, &self.encode()?)
    }

    fn publish(&self, store: &Files) -> Result<Value> {
        let data = self.encode()?;
        store.publish(FILE, &data)?;
        self.describe()
    }

    fn describe(&self) -> Result<Value> {
        let data = self.encode()?;
        let mut members = Vec::new();
        for role in &self.members {
            members.push(match role {
                Authority::Original => json!("original"),
                Authority::Revoked => json!("revoked"),
                Authority::Installed { slot, pair } => {
                    json!({"slot":slot,"fingerprint":pair.fingerprint()?})
                }
            });
        }
        Ok(
            json!({"version":1,"cluster":self.cluster,"revision":self.revision,
            "anchor":self.anchor, "members":members, "digest":fingerprint(&data)}),
        )
    }

    pub fn matches(&self, cluster: &str, root: &[u8]) -> bool {
        self.cluster == cluster && self.anchor == fingerprint(root)
    }

    fn key_dir(&self, dir: &Path, member: Option<Member>) -> Result<PathBuf> {
        if let Some(id) = member {
            match &self.members[id as usize] {
                Authority::Installed { slot, .. } => return Ok(dir.join(slot.to_string())),
                Authority::Revoked => return Err(invalid("voter_revoked")),
                Authority::Original => {}
            }
        }
        Ok(dir.to_owned())
    }

    pub fn issuer(&self, member: Member) -> Result<Option<CertificateDer<'static>>> {
        match &self.members[member as usize] {
            Authority::Installed { pair, .. } => {
                Ok(Some(CertificateDer::from(bytes(&pair.issuer)?)))
            }
            _ => Ok(None),
        }
    }

    pub fn replacement(&self, member: Member) -> Result<bool> {
        match &self.members[member as usize] {
            Authority::Original => Ok(false),
            Authority::Installed { .. } => Ok(true),
            Authority::Revoked => Err(invalid("voter_revoked")),
        }
    }

    pub fn check(&self, member: Member, renewed: bool, leaf: &[u8]) -> Result<()> {
        match &self.members[member as usize] {
            Authority::Original if !renewed => Ok(()),
            Authority::Installed { pair, .. } if renewed && bytes(&pair.leaf)? == leaf => Ok(()),
            _ => Err(invalid("wrong_voter_certificate")),
        }
    }
}

pub(super) fn create(dir: &Path, cluster: &str, trusted: &Path) -> Result<Value> {
    identity::Names::new(cluster)?;
    let root = identity::anchor(trusted)?;
    Manifest {
        version: 1,
        cluster: cluster.into(),
        anchor: fingerprint(&root),
        revision: 0,
        members: std::array::from_fn(|_| Authority::Original),
        used: BTreeSet::new(),
        mirror: None,
    }
    .publish(&Files::acquire(dir, true)?)
}

pub(super) fn change(
    dir: &Path,
    expected: u32,
    member: Member,
    install: Option<(NonZeroU32, &Path)>,
) -> Result<Value> {
    let store = Files::acquire(dir, false)?;
    let file = Manifest::parse(&store.read(FILE, LIMIT)?)?;
    if file.mirror.is_some() {
        return Err(invalid("managed_by_trust_feed"));
    }
    if expected != file.revision {
        return Err(invalid("stale_trust_revision"));
    }
    Edit::read(member, install)?
        .apply(&file, UnixTime::now())?
        .publish(&store)
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    member: Member,
    install: Option<(NonZeroU32, Issued)>,
}

impl Edit {
    fn read(member: Member, install: Option<(NonZeroU32, &Path)>) -> Result<Self> {
        let install = match install {
            None => None,
            Some((slot, report)) => {
                let issued: Issued = serde_json::from_slice(&publication::read(report, 4096)?)
                    .map_err(|_| invalid("invalid_voter_issue"))?;
                Some((slot, issued))
            }
        };
        Ok(Self { member, install })
    }

    fn apply(&self, trust: &Manifest, now: UnixTime) -> Result<Manifest> {
        let mut file = trust.clone();
        let member = self.member;
        let current = &mut file.members[member as usize];
        *current = if let Some((slot, issued)) = self.install.clone() {
            if !issued.ok
                || issued.op != "renew"
                || issued.version != 1
                || issued.valid_days != 90
                || issued.cluster != file.cluster
                || issued.pair.anchor != file.anchor
                || issued.member != member
                || issued.fingerprint != issued.pair.fingerprint()?
            {
                return Err(invalid("wrong_voter_issue"));
            }
            tls::validate_issued_voter(&file.cluster, member, &issued.pair, now)?;
            if file.used.len() >= MAX_KEYS {
                return Err(invalid("replacement_limit"));
            }
            if !file.used.insert(issued.fingerprint) {
                return Err(invalid("certificate_reuse"));
            }
            Authority::Installed {
                slot,
                pair: issued.pair,
            }
        } else {
            if matches!(current, Authority::Revoked) {
                return Err(invalid("voter_revoked"));
            }
            Authority::Revoked
        };
        file.revision = file
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("trust_limit"))?;
        file.encode()?;
        Ok(file)
    }
}

/// Retain the exact trust snapshot across an exchange. Reject an old
/// connection even if its frame arrived after a live trust change.
pub(super) struct Epoch {
    path: PathBuf,
    data: Vec<u8>,
    digest: String,
    continuous_from_ms: Option<u64>,
    pub trust: Manifest,
}

impl Epoch {
    fn read(path: PathBuf) -> Result<Self> {
        let data = publication::read(&path, LIMIT)?;
        let trust = Manifest::parse(&data)?;
        let digest = trust.source_digest()?;
        let continuous_from_ms = require_confirmation(&path, &trust, &digest)?;
        Ok(Self {
            trust,
            path,
            data,
            digest,
            continuous_from_ms,
        })
    }

    pub fn current(&self) -> Result<bool> {
        if publication::read(&self.path, LIMIT)? != self.data {
            return Ok(false);
        }
        Ok(require_confirmation(&self.path, &self.trust, &self.digest)? == self.continuous_from_ms)
    }
}

struct Cached {
    epoch: Arc<Epoch>,
    active: Option<Arc<tls::Tls>>,
}

pub(in super::super) struct Managed {
    dir: PathBuf,
    cluster: String,
    member: Option<Member>,
    cache: Mutex<Cached>,
    pub local: Peer,
    pub renewed: bool,
    pub anchor: String,
}

impl Managed {
    pub fn open(dir: &Path, cluster: &str, member: Option<Member>, trust: &Path) -> Result<Self> {
        let dir = publication::directory(dir)?;
        let epoch = Arc::new(Epoch::read(publication::directory(trust)?.join(FILE))?);
        let key = epoch.trust.key_dir(&dir, member)?;
        let tls = Arc::new(tls::Tls::build(&key, cluster, member, Some(epoch.clone()))?);
        Ok(Self {
            dir,
            cluster: cluster.into(),
            member,
            local: tls.local,
            renewed: tls.renewed,
            anchor: epoch.trust.anchor.clone(),
            cache: Mutex::new(Cached {
                epoch,
                active: Some(tls),
            }),
        })
    }

    pub fn recovery_grace(&self, owner: Member) -> Duration {
        if self.cache.lock().is_ok_and(|cache| {
            let trust = &cache.epoch.trust;
            trust.mirror.is_some() && trust.members[owner as usize] != Authority::Revoked
        }) {
            Duration::from_millis(CONFIRMATION_MS)
        } else {
            Duration::ZERO
        }
    }

    pub fn status(&self) -> Value {
        let Ok(cache) = self.cache.lock() else {
            return json!({"loaded":false});
        };
        json!({"revision":cache.epoch.trust.revision, "digest":cache.epoch.digest,
            "loaded":cache.active.is_some() && cache.epoch.current().unwrap_or(false)})
    }

    pub fn permits(&self, candidate: &Self) -> Result<bool> {
        let prior = self
            .cache
            .lock()
            .map_err(|_| invalid("restart_voter"))?
            .epoch
            .clone();
        let next = candidate
            .cache
            .lock()
            .map_err(|_| invalid("restart_voter"))?
            .epoch
            .clone();
        Ok(prior.path == next.path
            && prior.trust.mirror == next.trust.mirror
            && (prior.data == next.data
                || (next.trust.revision > prior.trust.revision
                    && next.trust.used.is_superset(&prior.trust.used))))
    }

    pub fn current(&self) -> Result<Arc<tls::Tls>> {
        let mut cache = self.cache.lock().map_err(|_| invalid("restart_voter"))?;
        if !cache.epoch.current()? {
            let next = Arc::new(Epoch::read(cache.epoch.path.clone())?);
            let old = &cache.epoch.trust;
            if next.trust.cluster != self.cluster
                || next.trust.anchor != self.anchor
                || next.trust.mirror != old.mirror
                || (next.data != cache.epoch.data && next.trust.revision <= old.revision)
                || !next.trust.used.is_superset(&old.used)
            {
                return Err(invalid("stale_voter_trust"));
            }
            cache.epoch = next;
            cache.active = None;
        }
        if let Some(active) = &cache.active {
            return Ok(active.clone());
        }
        let key = cache.epoch.trust.key_dir(&self.dir, self.member)?;
        let tls = Arc::new(tls::Tls::build(
            &key,
            &self.cluster,
            self.member,
            Some(cache.epoch.clone()),
        )?);
        if tls.local != self.local || (self.member.is_none() && tls.renewed != self.renewed) {
            return Err(invalid("wrong_region_identity"));
        }
        cache.active = Some(tls.clone());
        Ok(tls)
    }
}
