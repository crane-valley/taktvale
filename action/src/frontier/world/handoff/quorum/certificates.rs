//! Durable authorization is independent of wall time and local key files.
//! A live issuer and leaf are checked before nomination and on each handshake.
use super::{Result, Roster, invalid, roster::Grant};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, sync::Arc};

const MAX_REPLACEMENTS: usize = 128;
const MAX_PUBLIC_BYTES: usize = 640;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Subject {
    #[serde(rename = "player-1")]
    One,
    #[serde(rename = "player-2")]
    Two,
    #[serde(rename = "player-3")]
    Three,
    #[serde(rename = "player-4")]
    Four,
    Steward,
}

impl Subject {
    pub const ALL: [Self; 5] = [Self::One, Self::Two, Self::Three, Self::Four, Self::Steward];

    pub fn player(self) -> Option<usize> {
        (self != Self::Steward).then_some(self as usize)
    }

    pub fn label(self) -> &'static str {
        ["player-1", "player-2", "player-3", "player-4", "steward"][self as usize]
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Public {
    pub anchor: String,
    pub issuer: String,
    pub leaf: String,
}

pub(super) fn bytes(text: &str) -> Result<Vec<u8>> {
    if text.is_empty()
        || text.len() > 2 * MAX_PUBLIC_BYTES
        || !text.len().is_multiple_of(2)
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid("invalid_public_certificate"));
    }
    (0..text.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&text[i..i + 2], 16)
                .map_err(|_| invalid("invalid_public_certificate"))
        })
        .collect()
}

pub(super) fn fingerprint(der: &[u8]) -> String {
    format!("{:x}", Sha256::digest(der))
}

impl Public {
    pub fn fingerprint(&self) -> Result<String> {
        if !super::digest(&self.anchor) {
            return Err(invalid("invalid_region_root"));
        }
        Ok(fingerprint(&bytes(&self.leaf)?))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Credential {
    Install(Public),
    Revoke,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    pub subject: Subject,
    pub credential: Credential,
}

#[derive(Default, Clone, Debug, Eq, PartialEq)]
pub(super) enum Access {
    #[default]
    Original,
    Current {
        fingerprint: String,
        public: Arc<Public>,
    },
    Revoked,
}

#[derive(Default, Clone, Debug, Eq, PartialEq)]
pub(super) struct Certificates {
    access: [Access; 5],
    used: BTreeSet<String>,
    revisions: u32,
}

impl Certificates {
    pub fn get(&self, subject: Subject) -> &Access {
        &self.access[subject as usize]
    }

    #[cfg(feature = "region-tls")]
    pub fn has_replacements(&self) -> bool {
        self.access
            .iter()
            .any(|key| matches!(key, Access::Current { .. }))
    }

    pub fn check_grants(&self, roster: Roster) -> Result<()> {
        for (i, grant) in roster.0.into_iter().enumerate() {
            if self.access[i] == Access::Revoked && !matches!(grant, Grant::Disabled {}) {
                return Err(invalid("certificate_revoked"));
            }
        }
        Ok(())
    }

    pub fn apply(&self, update: &Update, roster: &mut Option<Roster>) -> Result<Arc<Self>> {
        let mut next = self.clone();
        let slot = &mut next.access[update.subject as usize];
        *slot = match &update.credential {
            Credential::Revoke => {
                if *slot == Access::Revoked {
                    return Err(invalid("certificate_revoked"));
                }
                if let Some(player) = update.subject.player() {
                    roster.get_or_insert_with(Roster::default).0[player] = Grant::Disabled {};
                }
                Access::Revoked
            }
            Credential::Install(public) => {
                bytes(&public.issuer)?;
                let fingerprint = public.fingerprint()?;
                if next.used.len() >= MAX_REPLACEMENTS {
                    return Err(invalid("replacement_limit"));
                }
                if !next.used.insert(fingerprint.clone()) {
                    return Err(invalid("certificate_reuse"));
                }
                Access::Current {
                    fingerprint,
                    public: Arc::new(public.clone()),
                }
            }
        };
        next.revisions += 1;
        Ok(Arc::new(next))
    }

    pub fn summary(&self) -> serde_json::Value {
        use serde_json::json;
        let mut keys = json!({});
        for subject in Subject::ALL {
            keys[subject.label()] = match self.get(subject) {
                Access::Original => json!("original"),
                Access::Revoked => json!("revoked"),
                Access::Current { fingerprint, .. } => json!(fingerprint),
            };
        }
        json!({"revision":self.revisions, "identities":keys})
    }
}
