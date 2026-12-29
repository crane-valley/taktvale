//! A separately signed set of data groups compatible with a range of base releases.
use super::{
    Catalog, Group, Hash, Policy, Release, authenticate, open_member, prefix, records, select,
};
use anyhow::{Result, ensure};
use std::{
    io::{Read, Seek},
    num::NonZeroU32,
    ops::RangeInclusive,
};

/// Project-owned, nonzero IDs. Keep the namespace separate from base groups
/// and other add-ons, even if they use the same local product numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddonId {
    Expansion(NonZeroU32),
    Language(NonZeroU32),
}

impl AddonId {
    pub(in crate::release) fn fields(self) -> (u8, u32) {
        match self {
            Self::Expansion(id) => (1, id.get()),
            Self::Language(id) => (2, id.get()),
        }
    }

    pub fn directory_name(self) -> String {
        match self {
            Self::Expansion(id) => format!("expansion-{id:08x}"),
            Self::Language(id) => format!("language-{id:08x}"),
        }
    }
}

fn header(
    base: &Catalog,
    policy: Policy,
    id: AddonId,
    compatible: &RangeInclusive<u64>,
) -> Result<[u8; 96]> {
    let (kind, number) = id.fields();
    ensure!(policy.mod_publisher.is_none(), "invalid add-on policy");
    ensure!(
        policy.game == base.policy.game
            && policy.target == base.policy.target
            && base.policy.mod_publisher != Some(policy.publisher),
        "incompatible base policy"
    );
    ensure!(
        *compatible.start() != 0 && compatible.contains(&base.revision()),
        "incompatible base revision"
    );
    let mut bytes = [0u8; 96];
    bytes[..64].copy_from_slice(&prefix(policy, b"TVADD001"));
    bytes[9] = kind;
    bytes[32..36].copy_from_slice(&number.to_le_bytes());
    bytes[40..48].copy_from_slice(&compatible.start().to_le_bytes());
    bytes[48..56].copy_from_slice(&compatible.end().to_le_bytes());
    bytes[64..].copy_from_slice(&base.policy.publisher);
    Ok(bytes)
}

/// Verify the base catalog first. Supply the independently trusted add-on ID,
/// exact add-on revision and publisher. Verify notices before activation.
/// Deciding whether the player owns this content belongs to the game.
pub struct AddonCatalog {
    policy: Policy,
    id: AddonId,
    compatible: RangeInclusive<u64>,
    notices: Hash,
    groups: Vec<Group>,
}

impl AddonCatalog {
    pub fn open(bytes: &[u8], base: &Catalog, policy: Policy, expected: AddonId) -> Result<Self> {
        let (body, rows) = authenticate(bytes, policy)?;
        let compatible = u64::from_le_bytes(body[40..48].try_into()?)
            ..=u64::from_le_bytes(body[48..56].try_into()?);
        ensure!(
            body[..96] == header(base, policy, expected, &compatible)?,
            "add-on identity mismatch"
        );
        let groups = records(rows, policy, Some(expected))?;
        Ok(Self {
            policy,
            id: expected,
            compatible,
            notices: Hash::from_bytes(body[96..].try_into()?),
            groups,
        })
    }

    pub fn id(&self) -> AddonId {
        self.id
    }
    pub fn revision(&self) -> u64 {
        self.policy.revision
    }
    pub fn base_revisions(&self) -> RangeInclusive<u64> {
        self.compatible.clone()
    }
    pub fn notices(&self) -> Hash {
        self.notices
    }
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }
    pub fn group(&self, id: u32) -> Option<Group> {
        select(&self.groups, id)
    }

    /// Open just the selected group with the add-on's own content key.
    pub fn open_group<R: Read + Seek>(
        &self,
        id: u32,
        reader: R,
        key: Option<&[u8; 32]>,
    ) -> Result<Release<R>> {
        open_member(&self.groups, self.policy, id, reader, key)
    }
}

#[cfg(feature = "build")]
impl crate::release::publish::Publisher<'_> {
    /// Sign a data-only release under the add-on policy. The base publisher
    /// and allowed base revisions are part of the signed commitment.
    pub fn sign_addon(
        &self,
        base: &Catalog,
        id: AddonId,
        compatible: RangeInclusive<u64>,
        notices: Hash,
        groups: &[Group],
    ) -> Result<Vec<u8>> {
        let mut body = header(base, self.policy, id, &compatible)?.to_vec();
        body.extend(notices.as_bytes());
        let bytes = self.sign_records(body, groups, Some(id))?;
        AddonCatalog::open(&bytes, base, self.policy, id)?;
        Ok(bytes)
    }
}
