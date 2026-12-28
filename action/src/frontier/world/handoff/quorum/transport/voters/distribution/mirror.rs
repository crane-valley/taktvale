//! A durable policy and a short-lived confirmation have separate lifetimes.
//! Renewing a confirmation must not invalidate a current TLS connection.
use super::super::super::super::{Member, certificates::fingerprint, checksum, digest};
use super::super::{Authority, FILE, LIMIT, tls};
use super::{Feed, MAX_AGE_MS, Manifest, Position, Result, invalid};
use crate::publication::{self, Files};
use rustls::pki_types::UnixTime;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod tests;

const LEASE: &str = "confirmation.json";

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Binding {
    feed: String,
    host: usize,
}

impl Binding {
    pub(in super::super) fn valid(&self) -> bool {
        digest(&self.feed) && (1..=tls::distribution::HOSTS).contains(&self.host)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    binding: Binding,
    digest: String,
    observed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    continuous_from_ms: Option<u64>,
}

pub(super) fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| d.as_millis().try_into().ok())
        .ok_or_else(|| invalid("invalid_distribution_clock"))
}

fn recent(observed: u64, at: u64) -> bool {
    at.checked_sub(observed).is_some_and(|age| age < MAX_AGE_MS)
}

impl Confirmation {
    fn checked(raw: &[u8], binding: &Binding, digest: &str) -> Result<Self> {
        let (proof, _): (Confirmation, String) =
            serde_json::from_slice(raw).map_err(|_| invalid("voter_trust_unconfirmed"))?;
        if proof.binding != *binding
            || proof.digest != digest
            || proof
                .continuous_from_ms
                .is_some_and(|first| first > proof.observed_ms)
            || proof.encode()? != raw
            || !recent(proof.observed_ms, now()?)
        {
            return Err(invalid("voter_trust_unconfirmed"));
        }
        Ok(proof)
    }

    fn encode(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&(
            self,
            checksum(b"taktvale-trust-confirmation-v1\0", self),
        ))?)
    }
}

pub(in super::super) fn require_confirmation(
    path: &Path,
    trust: &Manifest,
    digest: &str,
) -> Result<Option<u64>> {
    if let Some(binding) = &trust.mirror {
        let raw = publication::read(&path.with_file_name(LEASE), 512)
            .map_err(|_| invalid("voter_trust_unconfirmed"))?;
        return Ok(Confirmation::checked(&raw, binding, digest)?.continuous_from_ms);
    }
    Ok(None)
}

impl Manifest {
    pub(in super::super) fn source_digest(&self) -> Result<String> {
        if self.mirror.is_none() {
            return Ok(fingerprint(&self.encode()?));
        }
        Ok(fingerprint(&self.clone().source().encode()?))
    }

    fn source(mut self) -> Self {
        self.version = 1;
        self.mirror = None;
        self
    }

    fn bound(mut self, binding: Binding) -> Self {
        self.version = 2;
        self.mirror = Some(binding);
        self
    }

    pub(super) fn position(&self) -> Result<Position> {
        Ok(Position {
            revision: self.revision,
            digest: self.source_digest()?,
        })
    }

    pub(super) fn check_source(&self, feed: &Feed) -> Result<()> {
        if self.mirror.is_some()
            || self.cluster != feed.cluster
            || self.anchor != feed.anchor
            || self.revision < feed.revision
            || (self.revision == feed.revision && self.source_digest()? != feed.digest)
        {
            return Err(invalid("wrong_trust_source"));
        }
        Ok(())
    }

    // A disconnected host can miss more than one administrative update.
    // Never infer an un-revocation or a key's return from a higher number.
    pub(super) fn check_next(&self, next: &Self) -> Result<()> {
        self.check_next_at(next, |_| Ok(UnixTime::now()))
    }

    pub(super) fn check_next_at(
        &self,
        next: &Self,
        checked_at: impl Fn(Member) -> Result<UnixTime>,
    ) -> Result<()> {
        let steps = next.revision.saturating_sub(self.revision) as usize;
        if steps == 0
            || self.cluster != next.cluster
            || self.anchor != next.anchor
            || next.mirror.is_some()
            || !next.used.is_superset(&self.used)
        {
            return Err(invalid("conflicting_voter_trust"));
        }
        // Each installation consumes one new fingerprint. A withdrawal
        // consumes an active member, including a missed installation.
        let installs = next.used.len() - self.used.len();
        let Some(withdrawals) = steps.checked_sub(installs) else {
            return Err(invalid("conflicting_voter_trust"));
        };
        let active = |m: &Manifest| {
            m.members
                .iter()
                .filter(|p| **p != Authority::Revoked)
                .count()
        };
        if withdrawals.saturating_add(active(next)) > installs + active(self)
            || (self.members == next.members && (withdrawals == 0 || active(next) == 3))
        {
            return Err(invalid("conflicting_voter_trust"));
        }
        let mut installed = 0;
        let mut revoked = 0;
        for member in [Member::A, Member::B, Member::C] {
            let i = member as usize;
            if self.members[i] == next.members[i] {
                continue;
            }
            match &next.members[i] {
                Authority::Original => return Err(invalid("retired_voter_identity")),
                Authority::Installed { pair, .. } => {
                    installed += 1;
                    if self.used.contains(&pair.fingerprint()?) {
                        return Err(invalid("certificate_reuse"));
                    }
                    tls::validate_issued_voter(&self.cluster, member, pair, checked_at(member)?)?;
                }
                Authority::Revoked => revoked += 1,
            }
        }
        if installed > installs || revoked > withdrawals {
            return Err(invalid("conflicting_voter_trust"));
        }
        Ok(())
    }
}

pub(super) fn enroll(dir: &Path, base: &Manifest, feed: &Feed, host: usize) -> Result<()> {
    let store = Files::acquire(dir, true)?;
    let binding = Binding {
        feed: feed.id(),
        host,
    };
    base.clone().bound(binding).persist(&store)
}

pub(super) struct Mirror {
    store: Files,
    pub(super) binding: Binding,
    managed: bool,
    trust: Manifest,
    pub position: Position,
}

impl Mirror {
    pub fn open(dir: &Path, feed: &Feed, host: usize) -> Result<Self> {
        let store = Files::acquire(dir, false)?;
        let file = Manifest::parse(&store.read(FILE, LIMIT)?)?;
        let binding = Binding {
            feed: feed.id(),
            host,
        };
        if file.mirror.as_ref() != Some(&binding) {
            return Err(invalid("wrong_trust_mirror"));
        }
        let trust = file.source();
        trust.check_source(feed)?;
        let position = trust.position()?;
        Ok(Self {
            store,
            binding,
            managed: feed.managed(),
            trust,
            position,
        })
    }

    pub fn invalidate(&self) -> Result<()> {
        if !self.store.read(LEASE, 512).is_ok_and(|raw| raw.is_empty()) {
            self.store.publish(LEASE, b"")?;
        }
        Ok(())
    }

    fn confirmed(&self) -> Option<Confirmation> {
        let raw = self.store.read(LEASE, 512).ok()?;
        Confirmation::checked(&raw, &self.binding, &self.position.digest)
            .ok()
            .filter(|proof| proof.continuous_from_ms.is_some() == self.managed)
    }

    fn unchanged(&self) -> Result<bool> {
        Ok(self.store.read(FILE, LIMIT)?
            == self.trust.clone().bound(self.binding.clone()).encode()?)
    }

    pub fn fresh(&self) -> bool {
        self.unchanged().unwrap_or(false) && self.confirmed().is_some()
    }

    pub fn apply(&mut self, snapshot: Option<Manifest>, observed: u64) -> Result<()> {
        if !recent(observed, now()?) {
            return Err(invalid("expired_distribution_response"));
        }
        if !self.unchanged()? {
            return Err(invalid("mirror_changed"));
        }
        if let Some(next) = snapshot {
            self.trust.check_next(&next)?;
            let position = next.position()?;
            let bound = next.clone().bound(self.binding.clone());
            let result = bound.persist(&self.store);
            // A directory sync can fail after replacement. Keep the visible
            // high-water mark, but require another poll before authorizing it.
            if result.is_ok() || self.store.read(FILE, LIMIT)? == bound.encode()? {
                self.trust = next;
                self.position = position;
            }
            result?;
        }
        let prior = self.confirmed();
        let at = now()?;
        if prior.as_ref().is_none_or(|old| {
            // A small advance matters near expiry. Repeated relays of
            // the same observation must not move the proof backwards.
            let last = old.observed_ms;
            observed.saturating_sub(last) >= MAX_AGE_MS / 3
                || (!self.managed && observed < last)
                || (self.managed
                    && observed > last
                    && at.saturating_sub(last) >= 2 * MAX_AGE_MS / 3)
        }) {
            // A renewal may keep a connection, but a gap fences it even
            // when the next confirmed policy has exactly the same bytes.
            let continuous_from_ms = self
                .managed
                .then(|| prior.and_then(|p| p.continuous_from_ms).unwrap_or(observed));
            let proof = Confirmation {
                binding: self.binding.clone(),
                digest: self.position.digest.clone(),
                observed_ms: observed,
                continuous_from_ms,
            };
            self.store.publish(LEASE, &proof.encode()?)?;
        }
        Ok(())
    }
}
