//! Offline writer for trusted, independently pinned cooked input.
//! Keep signing material on the publisher. Never ship it with a player.
use super::{
    Hash, Policy, Protection, Role,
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
/// independently verified base index digest.
pub struct Publisher<'a> {
    pub policy: Policy,
    pub seed: &'a [u8; 32],
    pub content_key: Option<&'a [u8; 32]>,
}

impl Publisher<'_> {
    pub fn seal(
        &self,
        source: impl Read + Seek,
        pin: Hash,
        output: impl Read + Write + Seek,
    ) -> Result<()> {
        self.write(source, pin, output, Role::Base)
    }

    pub fn seal_mod(
        &self,
        source: impl Read + Seek,
        pin: Hash,
        base_pin: Hash,
        output: impl Read + Write + Seek,
    ) -> Result<()> {
        self.write(source, pin, output, Role::Mod(base_pin))
    }

    fn write(
        &self,
        mut source: impl Read + Seek,
        pin: Hash,
        mut output: impl Read + Write + Seek,
        role: Role,
    ) -> Result<()> {
        let publisher = self.policy.signer(role)?;
        let pair = signing_key(self.seed)?;
        ensure!(
            pair.public_key().as_ref() == publisher,
            "wrong signing seed"
        );
        ensure!(
            output.seek(SeekFrom::End(0))? == 0,
            "expected empty staging stream"
        );
        if let Some(key) = self.content_key {
            let derived = public_key(key)?;
            ensure!(
                derived != self.policy.publisher && Some(derived) != self.policy.mod_publisher,
                "content key must differ from signing seeds"
            );
        }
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
        Pack::open(checked, pin, self.policy.target)?.verify()
    }
}
