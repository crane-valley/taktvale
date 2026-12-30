use super::{Hash, Policy, Protection, Role};
use crate::{FOOTER, MAX_DATA, MAX_DEPS, MAX_PRODUCTS, PAGE, ROW};
use anyhow::{Result, ensure};
use ring::{
    aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey},
    hkdf, signature,
};
use std::io::{self, Read, Seek, SeekFrom};
use zeroize::Zeroizing;

const BODY: usize = 168;
const HEADER: usize = BODY + 64;
const TAG: usize = 16;
const BLOCK: u64 = PAGE as u64;
const MAX_PLAIN: u64 =
    MAX_DATA + (MAX_PRODUCTS * (ROW + MAX_DEPS * 4 + 32) + FOOTER) as u64 + 32 * (MAX_DATA / BLOCK);

pub(super) struct Frame {
    pub body: [u8; BODY],
    pub key: Option<LessSafeKey>,
    len: u64,
}

impl Frame {
    pub fn new(
        policy: Policy,
        role: Role,
        len: u64,
        pin: Hash,
        salt: Option<[u8; 32]>,
        secret: Option<&[u8; 32]>,
    ) -> Result<Self> {
        ensure!((1..=MAX_PLAIN).contains(&len), "invalid pack length");
        let mut body = [0; BODY];
        body[..8].copy_from_slice(b"TVSEAL01");
        body[8] = match policy.protection {
            Protection::Signed => 1,
            Protection::Encrypted => 2,
        };
        match role {
            Role::Base => {}
            Role::Mod(parent) => {
                body[9] = 1;
                body[72..104].copy_from_slice(parent.as_bytes());
            }
            Role::Group { id, addon } => {
                ensure!(id != 0, "missing group ID");
                if let Some(addon) = addon {
                    ensure!(policy.mod_publisher.is_none(), "mods disabled for add-ons");
                    let (kind, number) = addon.fields();
                    body[9] = 3;
                    body[76] = kind;
                    body[80..84].copy_from_slice(&number.to_le_bytes());
                } else {
                    body[9] = 2;
                }
                body[72..76].copy_from_slice(&id.to_le_bytes());
            }
        }
        if let Some(key) = policy.mod_publisher {
            body[10] = 1;
            body[136..].copy_from_slice(&key);
        }
        body[12..16].copy_from_slice(&policy.target.to_le_bytes());
        body[16..24].copy_from_slice(&policy.game.to_le_bytes());
        body[24..32].copy_from_slice(&policy.revision.to_le_bytes());
        body[32..40].copy_from_slice(&len.to_le_bytes());
        body[40..72].copy_from_slice(pin.as_bytes());

        let key = match (policy.protection, secret, salt) {
            (Protection::Signed, None, None) => None,
            (Protection::Encrypted, Some(bytes), Some(salt)) if salt != [0; 32] => {
                body[104..136].copy_from_slice(&salt);
                ensure!(
                    *bytes != [0; 32]
                        && *bytes != policy.publisher
                        && Some(*bytes) != policy.mod_publisher,
                    "invalid content key"
                );
                let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(bytes);
                let info = [b"TVSEAL01/ChaCha20-Poly1305".as_slice(), &body];
                let okm = prk
                    .expand(&info, &CHACHA20_POLY1305)
                    .map_err(|_| anyhow::anyhow!("content key derivation failed"))?;
                Some(LessSafeKey::new(UnboundKey::from(okm)))
            }
            _ => anyhow::bail!("protection mode, salt and key disagree"),
        };
        Ok(Self { body, key, len })
    }

    fn physical_len(&self) -> u64 {
        physical_len(self.len, self.key.is_some())
    }
}

pub(super) fn physical_len(len: u64, encrypted: bool) -> u64 {
    let tags = if encrypted {
        len.div_ceil(BLOCK) * TAG as u64
    } else {
        0
    };
    HEADER as u64 + len + tags
}

// Each seal derives a new file key with a fresh random salt. A writer
// processes each page number exactly once in increasing order.
pub(super) fn nonce(page: u64) -> Nonce {
    let mut bytes = [0; 12];
    bytes[4..].copy_from_slice(&page.to_be_bytes());
    Nonce::assume_unique_for_key(bytes)
}

pub(super) struct Source<R> {
    reader: R,
    frame: Frame,
    header: [u8; HEADER],
    position: u64,
    cached: Option<u64>,
    buffer: Zeroizing<Vec<u8>>,
}

impl<R: Read + Seek> Source<R> {
    pub fn open(
        mut reader: R,
        policy: Policy,
        role: Role,
        key: Option<&[u8; 32]>,
        cap: u64,
    ) -> Result<(Self, Hash)> {
        let publisher = policy.signer(role)?;
        let end = reader.seek(SeekFrom::End(0))?;
        ensure!(end <= cap, "release byte limit exceeded");
        reader.rewind()?;
        let mut header = [0; HEADER];
        reader.read_exact(&mut header)?;
        let (body, signature) = header.split_at(BODY);
        signature::UnparsedPublicKey::new(&signature::ED25519, publisher)
            .verify(body, signature)
            .map_err(|_| anyhow::anyhow!("release signature mismatch"))?;
        let len = u64::from_le_bytes(body[32..40].try_into()?);
        let pin = Hash::from_bytes(body[40..72].try_into()?);
        let field: [u8; 32] = body[104..136].try_into()?;
        let salt = field.iter().any(|&byte| byte != 0).then_some(field);
        let frame = Frame::new(policy, role, len, pin, salt, key)?;
        ensure!(frame.body == body, "release policy or base mismatch");
        ensure!(frame.physical_len() == end, "release length mismatch");
        let size = if frame.key.is_some() { PAGE + TAG } else { 0 };
        Ok((
            Self {
                reader,
                frame,
                header,
                position: 0,
                cached: None,
                buffer: Zeroizing::new(vec![0; size]),
            },
            pin,
        ))
    }

    pub(super) fn commitment(&self) -> Hash {
        crate::hash(&self.header)
    }

    pub(super) fn mod_parent(&self, pin: Hash) -> Hash {
        if matches!(self.header[9], 2 | 3) {
            self.commitment()
        } else {
            pin
        }
    }

    fn check_frame(&mut self) -> io::Result<()> {
        let end = self.reader.seek(SeekFrom::End(0))?;
        self.reader.rewind()?;
        let mut current = [0; HEADER];
        self.reader.read_exact(&mut current)?;
        if end != self.frame.physical_len() || current != self.header {
            return Err(io::Error::other("release changed during verification"));
        }
        Ok(())
    }
}

impl<R: Read + Seek> Seek for Source<R> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.frame.len.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
        }
        .filter(|&offset| offset <= self.frame.len)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid pack position"))?;
        // Never carry a verified page across independent lookups.
        self.cached = None;
        self.position = next;
        Ok(next)
    }
}

impl<R: Read + Seek> Read for Source<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.position == self.frame.len {
            // Full pack verification probes exactly one byte past the inner directory.
            self.check_frame()?;
            return Ok(0);
        }
        let Some(key) = &self.frame.key else {
            let limit = (self.frame.len - self.position).min(out.len() as u64) as usize;
            self.reader
                .seek(SeekFrom::Start(HEADER as u64 + self.position))?;
            let count = self.reader.read(&mut out[..limit])?;
            self.position += count as u64;
            return Ok(count);
        };
        let page = self.position / BLOCK;
        let size = (self.frame.len - page * BLOCK).min(BLOCK) as usize;
        if self.cached != Some(page) {
            self.cached = None;
            let bytes = &mut self.buffer[..size + TAG];
            self.reader
                .seek(SeekFrom::Start(HEADER as u64 + page * (BLOCK + TAG as u64)))?;
            self.reader.read_exact(bytes)?;
            key.open_in_place(nonce(page), Aad::from(&self.frame.body), bytes)
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "release page authentication failed",
                    )
                })?;
            self.cached = Some(page);
        }
        let at = (self.position % BLOCK) as usize;
        let count = out.len().min(size - at);
        out[..count].copy_from_slice(&self.buffer[at..at + count]);
        self.position += count as u64;
        Ok(count)
    }
}
