//! Offline, role-separated key envelopes. The operator supplies the current
//! trusted authority and fresh vault keys independently of the installation.
use super::{Keys, keys, path, public, text};
use crate::{parse_object, read_bounded, store};
use anyhow::{Context, Result, ensure};
use ring::{
    aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey},
    hkdf,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};
use taktvale_pack::{
    Hash, hash,
    release::{
        Policy, Protection,
        publish::{public_key, random_key},
        read_key_pipe,
    },
};
use zeroize::Zeroizing;

type Key = Zeroizing<[u8; 32]>;
const MAGIC: &[u8; 8] = b"TVKEY001";
const SALT: usize = 32;
const TAG: usize = 16;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Authority {
    version: u32,
    game: u64,
    target: u32,
    generation: u64,
    retired_through: u64,
    minimum_revision: u64,
    publisher: String,
}

impl Authority {
    fn read(file: &OsStr) -> Result<Self> {
        let bytes = read_bounded(&path(Path::new(file))?, 4096)?;
        let value: Self =
            parse_object(&bytes).map_err(|_| anyhow::anyhow!("invalid key authority"))?;
        ensure!(
            value.version == 1
                && value.generation > 0
                && matches!(
                    value.generation.checked_sub(value.retired_through),
                    Some(0 | 1)
                ),
            "invalid key generation"
        );
        value.profile()?.validate()?;
        Ok(value)
    }

    fn profile(&self) -> Result<Policy> {
        Ok(Policy {
            game: self.game,
            target: self.target,
            revision: self.minimum_revision,
            protection: Protection::Encrypted,
            publisher: public(&self.publisher)?,
            mod_publisher: None,
        })
    }

    fn approve(&self, policy: Policy) -> Result<()> {
        let trusted = self.profile()?;
        ensure!(
            self.generation > self.retired_through,
            "key generation retired"
        );
        ensure!(
            policy.game == trusted.game
                && policy.target == trusted.target
                && policy.protection == Protection::Encrypted
                && policy.publisher == trusted.publisher
                && policy.revision >= self.minimum_revision,
            "release outside key authority"
        );
        Ok(())
    }

    fn header(&self, role: Role) -> Result<Vec<u8>> {
        let mut out = Vec::from(*MAGIC);
        out.push(role as u8);
        out.extend_from_slice(&self.game.to_le_bytes());
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.generation.to_le_bytes());
        out.extend_from_slice(&public(&self.publisher)?);
        Ok(out)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Publisher = 1,
    Runtime = 2,
}

impl Role {
    fn bytes(self) -> usize {
        match self {
            Self::Publisher => 64,
            Self::Runtime => 32,
        }
    }
}

fn derive(root: &Key, header: &[u8], salt: &[u8; SALT]) -> Result<LessSafeKey> {
    ensure!(**root != [0; 32], "missing wrapping key");
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&root[..]);
    let info = [b"Taktvale release key envelope v1".as_slice(), header];
    let okm = prk
        .expand(&info, &CHACHA20_POLY1305)
        .map_err(|_| anyhow::anyhow!("key derivation failed"))?;
    Ok(LessSafeKey::new(UnboundKey::from(okm)))
}

// Each envelope uses an independent key derived with a fresh 256-bit salt.
// The derived key is used for exactly one message.
fn nonce() -> Nonce {
    Nonce::assume_unique_for_key([0; 12])
}

fn wrap(
    authority: &Authority,
    role: Role,
    root: &Key,
    seed: &Key,
    content: &Key,
) -> Result<Vec<u8>> {
    let mut header = authority.header(role)?;
    let salt = random_key()?;
    let aead = derive(root, &header, &salt)?;
    header.extend_from_slice(&salt[..]);
    let mut data = Zeroizing::new(Vec::with_capacity(role.bytes() + TAG));
    if role == Role::Publisher {
        data.extend_from_slice(&seed[..]);
    }
    data.extend_from_slice(&content[..]);
    aead.seal_in_place_append_tag(nonce(), Aad::from(&header), &mut *data)
        .map_err(|_| anyhow::anyhow!("envelope creation failed"))?;
    header.extend_from_slice(&data);
    Ok(header)
}

fn unwrap_keys(authority: &Authority, role: Role, root: &Key, encoded: &[u8]) -> Result<Keys> {
    let header = authority.header(role)?;
    let (salt, payload) = encoded
        .strip_prefix(header.as_slice())
        .and_then(|rest| rest.split_first_chunk::<SALT>())
        .filter(|(_, payload)| payload.len() == role.bytes() + TAG)
        .context("wrong envelope identity, role or length")?;
    let aead = derive(root, &header, salt)?;
    let aad = Aad::from(&encoded[..encoded.len() - payload.len()]);
    let mut data = Zeroizing::new(payload.to_vec());
    let plain = aead
        .open_in_place(nonce(), aad, &mut data)
        .map_err(|_| anyhow::anyhow!("envelope authentication failed"))?;
    ensure!(plain.len() == role.bytes(), "invalid envelope payload");
    let mut signing = Zeroizing::new([0; 32]);
    let mut content = Zeroizing::new([0; 32]);
    if role == Role::Publisher {
        signing.copy_from_slice(&plain[..32]);
        ensure!(
            public_key(&signing)? == public(&authority.publisher)?,
            "wrong signing key"
        );
    }
    content.copy_from_slice(&plain[plain.len() - 32..]);
    ensure!(
        *content != [0; 32] && *content != *signing,
        "invalid content key"
    );
    Ok(Keys {
        signing,
        content: Some(content),
        wrapping: None,
    })
}

pub(super) struct Access(Option<(Authority, PathBuf)>);

impl Access {
    pub(super) fn raw() -> Self {
        Self(None)
    }

    pub(super) fn managed(file: &OsStr, envelope: &OsStr) -> Result<Self> {
        Ok(Self(Some((
            Authority::read(file)?,
            path(Path::new(envelope))?,
        ))))
    }

    pub(super) fn profile(&self, file: &OsStr) -> Result<Policy> {
        let policy = super::policy(file)?;
        if let Some((authority, _)) = &self.0 {
            authority.approve(policy)?;
        }
        Ok(policy)
    }

    pub(super) fn read(&self, policy: Policy, role: Role) -> Result<Keys> {
        let Some((authority, envelope)) = &self.0 else {
            return keys(
                role == Role::Publisher,
                policy.protection == Protection::Encrypted,
            );
        };
        authority.approve(policy)?;
        let data = read_bounded(envelope, 256)?;
        let mut root = Zeroizing::new([0; 32]);
        read_key_pipe(&mut [&mut *root]).context("expected one wrapping key")?;
        let mut keys = unwrap_keys(authority, role, &root, &data)?;
        keys.wrapping = Some(root);
        Ok(keys)
    }
}

fn write(root: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(root.join(name))?;
    out.write_all(data)?;
    Ok(out.sync_all()?)
}

pub(super) fn create(game: &OsStr, target: &OsStr, first: &OsStr, output: &OsStr) -> Result<Value> {
    generate(
        text(game)?.parse()?,
        text(target)?.parse()?,
        1,
        text(first)?.parse()?,
        output,
    )
}

pub(super) fn rotate(trust: &OsStr, first: &OsStr, output: &OsStr) -> Result<Value> {
    let old = Authority::read(trust)?;
    let first = text(first)?.parse()?;
    ensure!(
        first > old.minimum_revision,
        "increase the minimum revision"
    );
    generate(
        old.game,
        old.target,
        old.generation
            .checked_add(1)
            .context("generation exhausted")?,
        first,
        output,
    )
}

fn generate(
    game: u64,
    target: u32,
    generation: u64,
    minimum_revision: u64,
    output: &OsStr,
) -> Result<Value> {
    ensure!(
        game != 0 && target != 0 && minimum_revision != 0,
        "missing release identity"
    );
    let dest = path(Path::new(output))?;
    let mut publishing = Zeroizing::new([0; 32]);
    let mut runtime = Zeroizing::new([0; 32]);
    read_key_pipe(&mut [&mut *publishing, &mut *runtime]).context("expected two wrapping keys")?;
    ensure!(*publishing != *runtime, "use independent wrapping keys");
    let signing = random_key()?;
    let content = random_key()?;
    let authority = Authority {
        version: 1,
        game,
        target,
        generation,
        minimum_revision,
        retired_through: generation - 1,
        publisher: Hash::from_bytes(public_key(&signing)?).to_hex().to_string(),
    };
    authority.profile()?.validate()?;
    let publisher = wrap(&authority, Role::Publisher, &publishing, &signing, &content)?;
    let player = wrap(&authority, Role::Runtime, &runtime, &signing, &content)?;
    let profile = json!({"version":1, "game":game, "target":target, "revision":minimum_revision,
        "protection":"encrypted", "publisher":authority.publisher});
    super::package::reserve(&dest, |root| {
        write(root, "publisher.tvkey", &publisher)?;
        write(root, "runtime.tvkey", &player)?;
        for (role, key, file) in [
            (Role::Publisher, &publishing, "publisher.tvkey"),
            (Role::Runtime, &runtime, "runtime.tvkey"),
        ] {
            let keys = unwrap_keys(&authority, role, key, &read_bounded(&root.join(file), 256)?)?;
            ensure!(
                keys.content.as_deref() == Some(&*content),
                "key readback failed"
            );
        }
        let profile_data = serde_json::to_vec(&profile)?;
        let authority_data = serde_json::to_vec(&authority)?;
        for (name, bytes) in [
            ("profile.json", profile_data),
            ("authority.json", authority_data),
        ] {
            write(root, name, &bytes)?;
            ensure!(
                read_bounded(&root.join(name), 4096)? == bytes,
                "key metadata readback failed"
            );
        }
        #[cfg(unix)]
        {
            File::open(root)?.sync_all()?;
            File::open(root.parent().context("missing keyset parent")?)?.sync_all()?;
        }
        Ok(json!({"ok":true, "authority":authority, "readback_verified":true}))
    })
}

pub(super) fn retire(trust: &OsStr, output: &OsStr) -> Result<Value> {
    let mut authority = Authority::read(trust)?;
    ensure!(
        authority.retired_through < authority.generation,
        "already retired"
    );
    authority.retired_through = authority.generation;
    let bytes = serde_json::to_vec(&authority)?;
    let dest = path(Path::new(output))?;
    store::publish_new(
        dest.parent().context("missing authority parent")?,
        &dest,
        |out| {
            out.write_all(&bytes)?;
            Ok((hash(&bytes), json!({"ok":true,"authority":authority})))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek};

    fn read_back(envelope: &[u8]) -> Result<Vec<u8>> {
        let mut file = store::scratch(&std::env::temp_dir())?;
        file.write_all(envelope)?;
        file.rewind()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    #[test]
    fn envelopes_authenticate_identity_role_length_and_all_bytes() -> Result<()> {
        let wrapping = random_key()?;
        let signing = random_key()?;
        let content = random_key()?;
        let mut authority = Authority {
            version: 1,
            game: 71,
            target: 2,
            generation: 5,
            retired_through: 4,
            minimum_revision: 10,
            publisher: Hash::from_bytes(public_key(&signing)?).to_hex().to_string(),
        };
        let policy = authority.profile()?;
        authority.approve(policy)?;
        for changed in [
            Policy {
                revision: 9,
                ..policy
            },
            Policy {
                protection: Protection::Signed,
                ..policy
            },
            Policy {
                target: 3,
                ..policy
            },
            Policy { game: 72, ..policy },
            Policy {
                publisher: public_key(&*random_key()?)?,
                ..policy
            },
        ] {
            ensure!(authority.approve(changed).is_err());
        }
        for (role, other) in [
            (Role::Publisher, Role::Runtime),
            (Role::Runtime, Role::Publisher),
        ] {
            let issue = || read_back(&wrap(&authority, role, &wrapping, &signing, &content)?);
            let encoded = issue()?;
            let different = issue()?;
            let identity = authority.header(role)?;
            let salt = identity.len()..identity.len() + SALT;
            for bytes in [&encoded, &different] {
                ensure!(bytes.len() == salt.end + role.bytes() + TAG);
                ensure!(bytes.starts_with(&identity));
            }
            ensure!(encoded[salt.clone()] != different[salt]);
            let read = |data: &[u8]| unwrap_keys(&authority, role, &wrapping, data);
            let keys = read(&encoded)?;
            ensure!(keys.content.as_deref() == Some(&*content));
            ensure!(read(&different)?.content.as_deref() == Some(&*content));
            match role {
                Role::Publisher => ensure!(*keys.signing == *signing),
                Role::Runtime => ensure!(*keys.signing == [0; 32]),
            }
            ensure!(unwrap_keys(&authority, other, &wrapping, &encoded).is_err());
            ensure!(unwrap_keys(&authority, role, &random_key()?, &encoded).is_err());
            for i in 0..encoded.len() {
                ensure!(read(&encoded[..i]).is_err());
                let mut corrupt = encoded.clone();
                corrupt[i] ^= 1;
                ensure!(read(&corrupt).is_err());
            }
            let mut longer = encoded.clone();
            longer.push(0);
            ensure!(read(&longer).is_err());
            authority.generation += 1;
            ensure!(unwrap_keys(&authority, role, &wrapping, &encoded).is_err());
            authority.generation -= 1;
        }
        authority.retired_through = authority.generation;
        ensure!(authority.approve(policy).is_err());
        Ok(())
    }
}
