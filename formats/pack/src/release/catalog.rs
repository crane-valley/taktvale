//! Bind one delivery revision to exact files without re-encrypting unchanged groups.
pub(super) mod addon;
use super::{Hash, Pack, Policy, Protection, Release, Role, Source};
use addon::AddonId;
use anyhow::{Context, Result, ensure};
use ring::signature;
use std::io::{Read, Seek};

const PREFIX: usize = 128;
const RECORD: usize = 44;
const SIGNATURE: usize = 64;
pub const MAX_GROUPS: usize = 1024;
pub const MAX_CATALOG_BYTES: usize = PREFIX + RECORD * MAX_GROUPS + SIGNATURE;

/// Authorization for one immutable group. A previous catalog can supply
/// this record only after verification of the files being carried forward.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Group {
    id: u32,
    origin: Policy,
    header: Hash,
    addon: Option<AddonId>,
}

impl Group {
    pub(super) fn new(id: u32, origin: Policy, header: Hash, addon: Option<AddonId>) -> Self {
        Self {
            id,
            origin,
            header,
            addon,
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn sealed_revision(&self) -> u64 {
        self.origin.revision
    }

    pub fn file_name(&self) -> String {
        Self::name_for(self.id)
    }

    pub fn name_for(id: u32) -> String {
        format!("group-{id:08x}.tvseal")
    }
}

fn prefix(policy: Policy, magic: &[u8; 8]) -> [u8; 64] {
    let mut bytes = [0; 64];
    bytes[..8].copy_from_slice(magic);
    bytes[8] = match policy.protection {
        Protection::Signed => 1,
        Protection::Encrypted => 2,
    };
    bytes[12..16].copy_from_slice(&policy.target.to_le_bytes());
    bytes[16..24].copy_from_slice(&policy.game.to_le_bytes());
    bytes[24..32].copy_from_slice(&policy.revision.to_le_bytes());
    bytes
}

fn identity(policy: Policy) -> [u8; 64] {
    let mut bytes = prefix(policy, b"TVSET001");
    if let Some(key) = policy.mod_publisher {
        bytes[9] = 1;
        bytes[32..].copy_from_slice(&key);
    }
    bytes
}

/// Authenticate the catalog with a current, independently trusted policy.
/// A launcher must also compare the player and notice digests before use.
pub struct Catalog {
    policy: Policy,
    player: Hash,
    notices: Hash,
    groups: Vec<Group>,
}

fn authenticate(bytes: &[u8], policy: Policy) -> Result<(&[u8], &[u8])> {
    ensure!(
        (PREFIX + RECORD + SIGNATURE..=MAX_CATALOG_BYTES).contains(&bytes.len())
            && (bytes.len() - PREFIX - SIGNATURE).is_multiple_of(RECORD),
        "invalid catalog length"
    );
    let (body, sig) = bytes.split_at(bytes.len() - SIGNATURE);
    signature::UnparsedPublicKey::new(&signature::ED25519, policy.signer(Role::Base)?)
        .verify(body, sig)
        .map_err(|_| anyhow::anyhow!("catalog signature mismatch"))?;
    Ok(body.split_at(PREFIX))
}

fn records(rows: &[u8], policy: Policy, addon: Option<AddonId>) -> Result<Vec<Group>> {
    let mut groups = Vec::new();
    let mut last = 0;
    for row in rows.as_chunks::<RECORD>().0 {
        let id = u32::from_le_bytes(row[..4].try_into()?);
        let revision = u64::from_le_bytes(row[4..12].try_into()?);
        ensure!(
            id > last && (1..=policy.revision).contains(&revision),
            "invalid catalog group"
        );
        groups.push(Group::new(
            id,
            Policy { revision, ..policy },
            Hash::from_bytes(row[12..].try_into()?),
            addon,
        ));
        last = id;
    }
    Ok(groups)
}

fn select(groups: &[Group], id: u32) -> Option<Group> {
    groups
        .binary_search_by_key(&id, Group::id)
        .ok()
        .map(|i| groups[i])
}

fn open_member<R: Read + Seek>(
    groups: &[Group],
    policy: Policy,
    id: u32,
    reader: R,
    key: Option<&[u8; 32]>,
) -> Result<Release<R>> {
    let group = select(groups, id).context("unknown catalog group")?;
    let (source, pin) = Source::open(
        reader,
        group.origin,
        Role::Group {
            id,
            addon: group.addon,
        },
        key,
        u64::MAX,
    )?;
    ensure!(source.commitment() == group.header, "group seal mismatch");
    Ok(Release {
        pack: Pack::open(source, pin, policy.target)?,
        policy,
    })
}

impl Catalog {
    pub fn open(bytes: &[u8], policy: Policy) -> Result<Self> {
        let (body, rows) = authenticate(bytes, policy)?;
        ensure!(body[..64] == identity(policy), "catalog policy mismatch");
        let groups = records(rows, policy, None)?;
        Ok(Self {
            policy,
            player: Hash::from_bytes(body[64..96].try_into()?),
            notices: Hash::from_bytes(body[96..PREFIX].try_into()?),
            groups,
        })
    }

    pub fn revision(&self) -> u64 {
        self.policy.revision
    }

    pub fn player(&self) -> Hash {
        self.player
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

    /// Verify the selected seal and directory. Other groups and unrequested
    /// pages need not be loaded. Mods require approval for the current catalog revision.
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
impl super::publish::Publisher<'_> {
    /// Sign one authorization for the full installation. Verify reused
    /// groups under their previous catalog and the new installation on disk.
    pub fn sign_catalog(&self, player: Hash, notices: Hash, groups: &[Group]) -> Result<Vec<u8>> {
        let mut body = identity(self.policy).to_vec();
        body.extend(player.as_bytes());
        body.extend(notices.as_bytes());
        let bytes = self.sign_records(body, groups, None)?;
        Catalog::open(&bytes, self.policy)?;
        Ok(bytes)
    }

    fn sign_records(
        &self,
        mut body: Vec<u8>,
        groups: &[Group],
        addon: Option<AddonId>,
    ) -> Result<Vec<u8>> {
        ensure!(
            (1..=MAX_GROUPS).contains(&groups.len()),
            "invalid group count"
        );
        let signer = self.signer(Role::Base)?;
        let mut sorted = groups.to_vec();
        sorted.sort_unstable_by_key(Group::id);
        for group in sorted {
            ensure!(
                group.addon == addon,
                "group belongs to a different catalog identity"
            );
            ensure!(
                Policy {
                    revision: group.sealed_revision(),
                    ..self.policy
                } == group.origin,
                "group belongs to a different policy"
            );
            body.extend(group.id.to_le_bytes());
            body.extend(group.sealed_revision().to_le_bytes());
            body.extend(group.header.as_bytes());
        }
        let signature = signer.sign(&body);
        body.extend(signature.as_ref());
        Ok(body)
    }
}

#[cfg(feature = "build")]
impl<R: Read + Seek> Release<R> {
    /// Compare a new cook plan to the authenticated base directory without
    /// staging plaintext or opening the source objects. Verify the old file too.
    pub fn matches_inputs(&self, inputs: &[crate::build::Input]) -> Result<bool> {
        let order = crate::build::order(inputs)?;
        let index = &self.pack.base.index;
        if order.len() != index.entries.len() {
            return Ok(false);
        }
        for (slot, entry) in order.into_iter().zip(&index.entries) {
            let input = &inputs[slot];
            if input.product != entry.product
                || input.dependencies.len() != entry.dependencies.len()
                || !input.dependencies.iter().all(|id| {
                    index
                        .slots
                        .get(id)
                        .is_some_and(|i| entry.dependencies.binary_search(i).is_ok())
                })
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
