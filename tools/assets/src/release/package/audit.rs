//! Scan the exact player, notices and authenticated plaintext that will ship.
//! Always pair this bounded inspection with complete catalog and pack verification.
use super::{Install, NOTICES, PLAYER, install, player, read_bounded, store};
use crate::release::Keys;
use anyhow::{Context, Result, ensure};
use memchr::memmem;
use taktvale_pack::{PAGE, hash};
use zeroize::Zeroizing;

const BLOCK: usize = 1 << 20;
// The longest rule is a 32-byte key encoded as UTF-16LE hex.
const EDGE: usize = 128;

// window() rounds offsets relative to the start of each product.
const _: () =
    assert!(BLOCK.is_multiple_of(PAGE) && EDGE <= PAGE && player::PATH_OVERLAP + 2 <= EDGE);

pub(super) struct Scan {
    needles: Vec<Zeroizing<Vec<u8>>>,
}

impl Scan {
    fn add_text(&mut self, text: &[u8]) {
        self.needles.push(Zeroizing::new(text.to_vec()));
        self.needles
            .push(Zeroizing::new(text.iter().flat_map(|b| [*b, 0]).collect()));
    }

    pub(super) fn new(keys: &Keys) -> Self {
        let mut scan = Self {
            needles: Vec::new(),
        };
        for marker in [
            "BEGIN PRIVATE KEY",
            "BEGIN OPENSSH PRIVATE KEY",
            "BEGIN ENCRYPTED PRIVATE KEY",
            "BEGIN RSA PRIVATE KEY",
            "BEGIN EC PRIVATE KEY",
            "BEGIN DSA PRIVATE KEY",
            "aws_secret_access_key",
            "AWS_SECRET_ACCESS_KEY",
            "TVKEY001",
        ] {
            scan.add_text(marker.as_bytes());
        }
        for key in [
            Some(&*keys.signing),
            keys.content.as_deref(),
            keys.wrapping.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if *key == [0; 32] {
                continue;
            }
            scan.needles.push(Zeroizing::new(key.to_vec()));
            let mut hex = Zeroizing::new(Vec::with_capacity(64));
            const DIGITS: &[u8] = b"0123456789abcdef";
            for byte in key {
                hex.extend([
                    DIGITS[usize::from(byte >> 4)],
                    DIGITS[usize::from(byte & 15)],
                ]);
            }
            scan.add_text(&hex);
            hex.make_ascii_uppercase();
            scan.add_text(&hex);
        }
        assert!(scan.needles.iter().all(|needle| needle.len() <= EDGE));
        scan
    }

    fn inspect(&self, bytes: &[u8]) -> Result<()> {
        ensure!(
            self.needles
                .iter()
                .all(|marker| memmem::find(bytes, marker).is_none()),
            "possible key material in release"
        );
        Ok(())
    }

    pub(super) fn content(&self, bytes: &[u8], first: bool) -> Result<()> {
        self.inspect(bytes)?;
        player::check_data_paths(bytes, first)
    }
}

pub(super) fn inspect<C: install::Manifest>(install: &Install<C>, keys: &Keys) -> Result<u64> {
    let scan = Scan::new(keys);
    if let Some(expected) = install.catalog.executable() {
        let player = read_bounded(&install.root.join(PLAYER), player::LIMIT)?;
        ensure!(hash(&player) == expected, "player changed during audit");
        scan.inspect(&player).context("player audit")?;
    }
    {
        let data = install::notices(store::regular(&install.root.join(NOTICES))?)?;
        ensure!(
            hash(&data) == install.catalog.notices(),
            "notices changed during audit"
        );
        scan.content(&data, true).context("notices audit")?;
    }
    let mut inspected = 0;
    for group in install.catalog.groups() {
        let file = store::regular(&install.root.join(group.file_name()))?;
        let mut release = install
            .catalog
            .open_group(group.id(), file, keys.content.as_deref())?;
        for product in release.products().collect::<Vec<_>>() {
            let mut start = 0;
            while start < product.bytes {
                let count = usize::try_from((product.bytes - start).min((BLOCK + EDGE) as u64))?;
                let window = release.window(product.id, start, count, BLOCK + PAGE)?;
                scan.content(window.bytes(), start == 0).with_context(|| {
                    format!(
                        "group {} product {} audit window starting at byte {start}",
                        group.id(),
                        product.id
                    )
                })?;
                start += BLOCK as u64;
            }
            inspected += product.bytes;
        }
    }
    Ok(inspected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_pack::release::publish::random_key;

    #[test]
    fn scan_rejects_binary_and_text_keys_without_echoing_them() -> Result<()> {
        let keys = Keys {
            signing: random_key()?,
            content: Some(random_key()?),
            wrapping: Some(random_key()?),
        };
        let scan = Scan::new(&keys);
        for key in [
            &*keys.signing,
            keys.content.as_deref().unwrap(),
            keys.wrapping.as_deref().unwrap(),
        ] {
            let hex = Zeroizing::new(blake3::Hash::from_bytes(*key).to_hex().to_string());
            let wide = Zeroizing::new(
                hex.to_ascii_uppercase()
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            );
            for bad in [&key[..], hex.as_bytes(), &wide[..]] {
                let err = scan.inspect(bad).unwrap_err();
                ensure!(err.to_string() == "possible key material in release");
            }
        }
        scan.inspect(b"A public notice with a link and a license")?;
        Ok(())
    }
}
