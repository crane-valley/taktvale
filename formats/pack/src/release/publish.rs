//! Offline writer for trusted, independently pinned cooked input.
//! Keep signing material on the publisher. Never ship it with a player.
use super::{
    AddonId, Group, Hash, Policy, Protection, Role,
    stream::{Frame, Source, nonce},
};
use crate::{PAGE, Pack};
use anyhow::{Result, ensure};
use ring::{
    aead::Aad,
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use std::io::{Read, Seek, SeekFrom, Write};
use zeroize::Zeroizing;

/// Size of a sealed layout, including the signed header and any page tags.
pub fn sealed_bytes(layout: crate::build::Layout, protection: Protection) -> u64 {
    super::stream::physical_len(layout.bytes(), protection == Protection::Encrypted)
}

/// Generate separate random values for signing seeds and content keys.
pub fn random_key() -> Result<Zeroizing<[u8; 32]>> {
    let mut bytes = Zeroizing::new([0; 32]);
    SystemRandom::new()
        .fill(&mut *bytes)
        .map_err(|_| anyhow::anyhow!("system randomness unavailable"))?;
    Ok(bytes)
}

fn signing_key(seed: &[u8; 32]) -> Result<Ed25519KeyPair> {
    ensure!(*seed != [0; 32], "missing signing seed");
    Ed25519KeyPair::from_seed_unchecked(seed)
        .map_err(|_| anyhow::anyhow!("invalid Ed25519 signing seed"))
}

/// Derive the verifier once and pin it independently in the trusted game.
pub fn public_key(seed: &[u8; 32]) -> Result<[u8; 32]> {
    Ok(signing_key(seed)?.public_key().as_ref().try_into()?)
}

/// The destination must be empty, seekable and private until successful readback.
/// Always discard it on error. A mod uses its own signing seed and the
/// independently verified parent from `Release::mod_parent`.
pub struct Publisher<'a> {
    pub policy: Policy,
    pub seed: &'a [u8; 32],
    pub content_key: Option<&'a [u8; 32]>,
}

impl Publisher<'_> {
    /// Check the base signing seed and key policy before processing a large release.
    /// An encrypted base still needs verification with the supplied content key.
    pub fn validate_base_keys(&self) -> Result<()> {
        self.signer(Role::Base).map(drop)
    }

    pub fn seal(
        &self,
        source: impl Read + Seek,
        pin: Hash,
        output: impl Read + Write + Seek,
    ) -> Result<()> {
        self.write(source, pin, output, Role::Base).map(drop)
    }

    /// Seal a dependency-closed pack for use only through a signed catalog.
    pub fn seal_group(
        &self,
        id: u32,
        source: impl Read + Seek,
        pin: Hash,
        output: impl Read + Write + Seek,
    ) -> Result<Group> {
        self.seal_member(None, id, source, pin, output)
    }

    /// Bind a group to one expansion or language even if another uses
    /// the same publisher, target, revision and local group number.
    pub fn seal_addon_group(
        &self,
        addon: AddonId,
        id: u32,
        source: impl Read + Seek,
        pin: Hash,
        output: impl Read + Write + Seek,
    ) -> Result<Group> {
        self.seal_member(Some(addon), id, source, pin, output)
    }

    fn seal_member(
        &self,
        addon: Option<AddonId>,
        id: u32,
        source: impl Read + Seek,
        pin: Hash,
        output: impl Read + Write + Seek,
    ) -> Result<Group> {
        let header = self.write(source, pin, output, Role::Group { id, addon })?;
        Ok(Group::new(id, self.policy, header, addon))
    }

    pub fn seal_mod(
        &self,
        source: impl Read + Seek,
        pin: Hash,
        parent: Hash,
        output: impl Read + Write + Seek,
    ) -> Result<()> {
        self.write(source, pin, output, Role::Mod(parent)).map(drop)
    }

    pub(super) fn signer(&self, role: Role) -> Result<Ed25519KeyPair> {
        let publisher = self.policy.signer(role)?;
        let pair = signing_key(self.seed)?;
        ensure!(
            pair.public_key().as_ref() == publisher,
            "wrong signing seed"
        );
        if let Some(key) = self.content_key {
            let derived = public_key(key)?;
            ensure!(
                derived != self.policy.publisher && Some(derived) != self.policy.mod_publisher,
                "content key must differ from signing seeds"
            );
        }
        ensure!(
            self.content_key.is_some() == (self.policy.protection == Protection::Encrypted),
            "protection mode and key disagree"
        );
        Ok(pair)
    }

    fn write(
        &self,
        mut source: impl Read + Seek,
        pin: Hash,
        mut output: impl Read + Write + Seek,
        role: Role,
    ) -> Result<Hash> {
        let pair = self.signer(role)?;
        ensure!(
            output.seek(SeekFrom::End(0))? == 0,
            "expected empty staging stream"
        );
        let len = source.seek(SeekFrom::End(0))?;
        let mut plain = Pack::open(&mut source, pin, self.policy.target)?;
        if let Role::Mod(_) = role {
            ensure!(
                plain
                    .base
                    .index
                    .entries
                    .iter()
                    .all(|e| !e.product.replaceable && e.dependencies.is_empty()),
                "expected a data-only mod"
            );
        }
        plain.verify()?;
        let salt = match self.policy.protection {
            Protection::Signed => None,
            Protection::Encrypted => Some(
                ring::rand::generate::<[u8; 32]>(&SystemRandom::new())
                    .map_err(|_| anyhow::anyhow!("system randomness unavailable"))?
                    .expose(),
            ),
        };
        let frame = Frame::new(self.policy, role, len, pin, salt, self.content_key)?;
        output.write_all(&frame.body)?;
        output.write_all(pair.sign(&frame.body).as_ref())?;
        let mut buffer = Zeroizing::new(vec![0; PAGE]);
        source.rewind()?;
        let mut remaining = len;
        let mut page = 0;
        while remaining != 0 {
            let bytes = &mut buffer[..remaining.min(PAGE as u64) as usize];
            source.read_exact(bytes)?;
            if let Some(key) = &frame.key {
                let tag = key
                    .seal_in_place_separate_tag(nonce(page), Aad::from(&frame.body), bytes)
                    .map_err(|_| anyhow::anyhow!("cannot encrypt release page"))?;
                output.write_all(bytes)?;
                output.write_all(tag.as_ref())?;
            } else {
                output.write_all(bytes)?;
            }
            page += 1;
            remaining -= bytes.len() as u64;
        }
        ensure!(crate::at_eof(&mut source)?, "input changed while sealing");
        output.flush()?;
        let (checked, checked_pin) =
            Source::open(output, self.policy, role, self.content_key, u64::MAX)?;
        ensure!(checked_pin == pin, "unexpected release index");
        let header = checked.commitment();
        Pack::open(checked, pin, self.policy.target)?.verify()?;
        Ok(header)
    }
}
