use super::{
    Catalog, Policy, Protection, Release,
    publish::{Publisher, public_key, random_key},
};
use crate::{
    Hash, PAGE, Pack, Product,
    build::{Input, write},
    hash,
};
use anyhow::Result;
use std::io::{Cursor, Read, Seek, SeekFrom};
use zeroize::Zeroizing;

struct Fixture {
    policy: Policy,
    signing: Zeroizing<[u8; 32]>,
    mods: Zeroizing<[u8; 32]>,
    key: Option<Zeroizing<[u8; 32]>>,
}

impl Fixture {
    fn new(protection: Protection) -> Result<Self> {
        let signing = random_key()?;
        let mods = random_key()?;
        Ok(Self {
            policy: Policy {
                game: 102,
                target: 7,
                revision: 15,
                protection,
                publisher: public_key(&signing)?,
                mod_publisher: Some(public_key(&mods)?),
            },
            signing,
            mods,
            key: (protection == Protection::Encrypted)
                .then(random_key)
                .transpose()?,
        })
    }

    fn publisher(&self, overlay: bool) -> Publisher<'_> {
        Publisher {
            policy: self.policy,
            seed: if overlay { &self.mods } else { &self.signing },
            content_key: self.key.as_deref(),
        }
    }

    fn seal(&self, raw: &[u8], pin: Hash) -> Result<Vec<u8>> {
        let mut out = Cursor::new(Vec::new());
        self.publisher(false)
            .seal(Cursor::new(raw), pin, &mut out)?;
        Ok(out.into_inner())
    }

    fn open<'a>(&self, bytes: &'a [u8]) -> Result<Release<Cursor<&'a [u8]>>> {
        Release::open(Cursor::new(bytes), self.policy, self.key.as_deref())
    }
}

#[test]
fn planned_layout_matches_the_writer_across_page_boundaries() -> Result<()> {
    use crate::build::Layout;
    for size in [1, 63, 64, PAGE - 1, PAGE, PAGE + 1, 2 * PAGE + 3] {
        let data = vec![7; size];
        let input = |id, dependencies| Input {
            product: Product {
                id,
                kind: 1,
                version: 1,
                bytes: size as u64,
                digest: hash(&data),
                replaceable: false,
            },
            dependencies,
        };
        let left = [input(1, vec![]), input(2, vec![1])];
        let right = [input(3, vec![])];
        let layout = Layout::measure(&left)?
            .combined(Layout::measure(&right)?)
            .unwrap();
        let all = [input(3, vec![]), input(2, vec![1]), input(1, vec![])];
        assert_eq!(layout, Layout::measure(&all)?);
        let mut raw = Vec::new();
        let pin = write(&mut raw, 7, &all, |_| Ok(Cursor::new(&data)))?;
        assert_eq!(raw.len() as u64, layout.bytes());
        for mode in [Protection::Signed, Protection::Encrypted] {
            let sealed = Fixture::new(mode)?.seal(&raw, pin)?;
            assert_eq!(
                sealed.len() as u64,
                super::publish::sealed_bytes(layout, mode)
            );
        }
    }
    Ok(())
}

fn cook(data: &[u8], replaceable: bool, kind: u32) -> Result<(Vec<u8>, Hash)> {
    let mut raw = Vec::new();
    let input = Input {
        product: Product {
            id: 19,
            version: 3,
            kind,
            bytes: data.len() as u64,
            digest: hash(data),
            replaceable,
        },
        dependencies: Vec::new(),
    };
    let pin = write(&mut raw, 7, &[input], |_| Ok(data))?;
    Ok((raw, pin))
}

#[test]
fn catalog_pins_group_seals_and_reauthorizes_the_same_bytes() -> Result<()> {
    for mode in [Protection::Signed, Protection::Encrypted] {
        let f = Fixture::new(mode)?;
        let data = vec![7; 4 * PAGE];
        let (raw, pin) = cook(&data, true, 1)?;
        let publisher = f.publisher(false);
        let seal = |id| -> Result<_> {
            let mut out = Cursor::new(Vec::new());
            let group = publisher.seal_group(id, Cursor::new(&raw), pin, &mut out)?;
            Ok((group, out.into_inner()))
        };
        let (a, first) = seal(10)?;
        let (b, second) = seal(13)?;
        let key = f.key.as_deref();
        let player = hash(b"player");
        let notices = hash(b"notices");
        let bytes = publisher.sign_catalog(player, notices, &[b, a])?;
        assert_eq!(publisher.sign_catalog(player, notices, &[a, b])?, bytes);
        assert!(publisher.sign_catalog(player, notices, &[a, a]).is_err());
        assert!(publisher.sign_catalog(player, notices, &[]).is_err());
        assert!(seal(0).is_err());
        assert!(f.open(&first).is_err());
        let old = Catalog::open(&bytes, f.policy)?;
        assert_eq!(old.player(), player);
        assert_eq!(old.notices(), notices);
        assert_eq!(old.groups(), [a, b]);
        assert!(old.open_group(9, Cursor::new(&first), key).is_err());
        assert!(old.open_group(10, Cursor::new(&second), key).is_err());
        if mode == Protection::Encrypted {
            let (_, alternate) = seal(10)?;
            assert!(old.open_group(10, Cursor::new(alternate), key).is_err());
        }
        for i in [0, 8, 12, 24, 32, 64, 96, 128, 132, 140, bytes.len() - 1] {
            let mut changed = bytes.clone();
            changed[i] ^= 1;
            assert!(Catalog::open(&changed, f.policy).is_err());
        }
        for len in [0, 64, 193, bytes.len() - 1, super::MAX_CATALOG_BYTES + 1] {
            assert!(Catalog::open(&vec![0; len], f.policy).is_err());
        }
        let mut next = f.publisher(false);
        next.policy.revision += 1;
        let signed = next.sign_catalog(player, notices, &[a])?;
        assert!(Catalog::open(&signed, f.policy).is_err());
        assert!(Catalog::open(&bytes, next.policy).is_err());
        let new = Catalog::open(&signed, next.policy)?;
        assert!(new.open_group(13, Cursor::new(&second), key).is_err());
        let mut base = new.open_group(10, Cursor::new(first), key)?;
        assert_eq!(base.base_pin(), pin);
        assert_eq!(base.window(19, 1, 2, PAGE)?.bytes(), &[7, 7]);
        base.verify()?;
        let (layer, layer_pin) = cook(b"overlay", false, 1)?;
        let overlay = |policy, parent| -> Result<_> {
            let mut out = Cursor::new(Vec::new());
            let mut author = f.publisher(true);
            author.policy = policy;
            author.seal_mod(Cursor::new(&layer), layer_pin, parent, &mut out)?;
            Ok(out)
        };
        let other = old.open_group(13, Cursor::new(&second), key)?;
        for wrong in [
            overlay(f.policy, base.mod_parent())?,
            overlay(next.policy, pin)?,
            overlay(next.policy, other.mod_parent())?,
        ] {
            assert!(base.mount_mod(wrong, key, u64::MAX).is_err());
        }
        base.mount_mod(overlay(next.policy, base.mod_parent())?, key, u64::MAX)?;
        assert_eq!(base.mod_pin(), Some(layer_pin));
        next.policy.revision = 1;
        assert!(next.sign_catalog(player, notices, &[a]).is_err());
        next.policy = Policy {
            mod_publisher: None,
            ..f.policy
        };
        assert!(next.sign_catalog(player, notices, &[a]).is_err());
    }
    Ok(())
}

#[test]
fn optional_content_names_its_kind_publisher_and_compatible_base() -> Result<()> {
    use super::{AddonCatalog, AddonId};
    let game = Fixture::new(Protection::Signed)?;
    let (raw, pin) = cook(&vec![7; PAGE * 4], false, 1)?;
    let base = |game: &Fixture, revision| -> Result<_> {
        let mut p = game.publisher(false);
        p.policy.revision = revision;
        let mut out = Cursor::new(Vec::new());
        let group = p.seal_group(2, Cursor::new(&raw), pin, &mut out)?;
        let signed = p.sign_catalog(hash(b"player"), hash(b"notices"), &[group])?;
        Ok((Catalog::open(&signed, p.policy)?, signed, out.into_inner()))
    };
    let (current, base_bytes, base_group) = base(&game, 15)?;
    let other = Fixture::new(Protection::Signed)?;
    let (foreign, _, _) = base(&other, 15)?;
    let (next, _, _) = base(&game, 16)?;
    let (later, _, _) = base(&game, 17)?;
    let (early, _, _) = base(&game, 14)?;
    let notices = hash(b"optional notices");
    let three = 3u32.try_into()?;
    let four = 4u32.try_into()?;
    assert_eq!(
        AddonId::Expansion(three).directory_name(),
        "expansion-00000003"
    );
    assert_eq!(
        AddonId::Language(three).directory_name(),
        "language-00000003"
    );
    for (mode, id) in [
        (Protection::Signed, AddonId::Expansion(three)),
        (Protection::Encrypted, AddonId::Language(three)),
    ] {
        let mut extra = Fixture::new(mode)?;
        extra.policy.mod_publisher = None;
        extra.policy.revision = 1;
        let publisher = extra.publisher(false);
        let mut out = Cursor::new(Vec::new());
        let group = publisher.seal_addon_group(id, 2, Cursor::new(&raw), pin, &mut out)?;
        let data = out.into_inner();
        let (kind, number) = id.fields();
        assert_eq!(data[9], 3);
        assert_eq!(data[76], kind);
        assert_eq!(data[80..84], number.to_le_bytes());
        assert_eq!(&data[77..80], &[0; 3]);
        assert_eq!(&data[84..104], &[0; 20]);
        let mut repeated = Cursor::new(Vec::new());
        publisher.seal_addon_group(id, 2, Cursor::new(&raw), pin, &mut repeated)?;
        if mode == Protection::Encrypted {
            assert_ne!(data[104..136], repeated.get_ref()[104..136]);
        }
        let base_only = publisher.seal_group(2, Cursor::new(&raw), pin, Cursor::new(Vec::new()))?;
        assert!(
            publisher
                .sign_addon(&current, id, 15..=16, notices, &[base_only])
                .is_err()
        );
        assert!(
            publisher
                .sign_catalog(hash(b"player"), notices, &[group])
                .is_err()
        );
        let other_id = if id == AddonId::Language(three) {
            AddonId::Expansion(three)
        } else {
            AddonId::Language(three)
        };
        let mut other_bytes = Cursor::new(Vec::new());
        let other_group =
            publisher.seal_addon_group(other_id, 2, Cursor::new(&raw), pin, &mut other_bytes)?;
        assert!(
            publisher
                .sign_addon(&current, id, 15..=16, notices, &[other_group])
                .is_err()
        );
        assert!(
            publisher
                .sign_addon(
                    &current,
                    AddonId::Language(four),
                    15..=16,
                    notices,
                    &[group]
                )
                .is_err()
        );
        let sign =
            |base: &Catalog, id, range| publisher.sign_addon(base, id, range, notices, &[group]);
        let bytes = sign(&current, id, 15..=16)?;
        assert_eq!(&bytes[10..12], &[0; 2]);
        assert_eq!(&bytes[36..40], &[0; 4]);
        assert_eq!(&bytes[56..64], &[0; 8]);
        let open = |bytes: &[u8], base: &Catalog| AddonCatalog::open(bytes, base, extra.policy, id);
        let addon = open(&bytes, &current)?;
        assert_eq!(addon.id(), id);
        assert_eq!(addon.revision(), 1);
        assert_eq!(addon.base_revisions(), 15..=16);
        assert_eq!(addon.notices(), notices);
        assert_eq!(addon.groups(), [group]);
        let key = extra.key.as_deref();
        assert!(addon.open_group(2, other_bytes, key).is_err());
        let mut verified = open(&bytes, &next)?.open_group(2, Cursor::new(&data), key)?;
        assert_eq!(verified.window(19, 1, 2, PAGE)?.bytes(), [7, 7]);
        verified.verify()?;
        assert!(addon.open_group(2, Cursor::new(&base_group), key).is_err());
        assert!(current.open_group(2, Cursor::new(&data), key).is_err());
        assert!(addon.open_group(9, Cursor::new(&data), key).is_err());
        assert!(open(&base_bytes, &current).is_err());
        assert!(Catalog::open(&bytes, extra.policy).is_err());
        for base in [&foreign, &early, &later] {
            assert!(open(&bytes, base).is_err());
        }
        for wrong in [
            AddonId::Expansion(three),
            AddonId::Language(three),
            AddonId::Expansion(four),
        ] {
            if id != wrong {
                assert!(AddonCatalog::open(&bytes, &current, extra.policy, wrong).is_err());
            }
        }
        for i in [0, 9, 32, 41, 48, 68, 96, 131, bytes.len() - 1] {
            let mut changed = bytes.clone();
            changed[i] ^= 1;
            assert!(open(&changed, &current).is_err());
        }
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&*extra.signing)
            .expect("valid add-on seed");
        for offset in [8, 10, 11, 36, 39, 40, 56, 63] {
            let mut altered = bytes.clone();
            let (body, signature) = altered.split_at_mut(bytes.len() - 64);
            if offset == 40 {
                body[40..48].fill(0);
            } else {
                body[offset] ^= if offset == 8 { 3 } else { 1 };
            }
            signature.copy_from_slice(pair.sign(body).as_ref());
            let Err(error) = open(&altered, &current) else {
                panic!("invalid signed add-on header accepted at {offset}")
            };
            assert_eq!(
                error.to_string(),
                if offset == 40 {
                    "incompatible base revision"
                } else {
                    "add-on identity mismatch"
                }
            );
        }
        assert!(sign(&current, id, 0..=16).is_err());
        assert!(sign(&current, id, 16..=17).is_err());
        assert!(
            publisher
                .sign_addon(&current, id, 15..=16, notices, &[])
                .is_err()
        );
        assert!(
            publisher
                .sign_addon(&current, id, 15..=16, notices, &[group, group])
                .is_err()
        );
        let mut newer = extra.publisher(false);
        newer.policy.revision = 2;
        let update = newer.sign_addon(&current, id, 15..=17, notices, &[group])?;
        assert!(open(&update, &current).is_err());
        assert!(AddonCatalog::open(&bytes, &current, newer.policy, id).is_err());
        let carried = AddonCatalog::open(&update, &later, newer.policy, id)?;
        assert_eq!(carried.group(2).unwrap().sealed_revision(), 1);
        carried.open_group(2, Cursor::new(data), key)?.verify()?;
        let mut invalid = extra.publisher(false);
        invalid.policy.mod_publisher = Some(public_key(&extra.mods)?);
        assert!(
            invalid
                .sign_addon(&current, id, 15..=16, notices, &[group])
                .is_err()
        );
        let mut delegated = game.publisher(true);
        delegated.policy.publisher = public_key(&game.mods)?;
        delegated.policy.mod_publisher = None;
        let g =
            delegated.seal_addon_group(id, 2, Cursor::new(&raw), pin, Cursor::new(Vec::new()))?;
        assert!(
            delegated
                .sign_addon(&current, id, 15..=16, notices, &[g])
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn reuse_compares_the_complete_dependency_graph_in_canonical_order() -> Result<()> {
    let f = Fixture::new(Protection::Encrypted)?;
    let input = |id, dependencies| Input {
        product: Product {
            id,
            kind: 9,
            version: 3,
            bytes: 1,
            digest: hash(b"x"),
            replaceable: false,
        },
        dependencies,
    };
    let mut inputs = [
        input(1, vec![]),
        input(2, vec![]),
        input(3, vec![1]),
        input(4, vec![3, 2]),
    ];
    let mut raw = Vec::new();
    let pin = write(&mut raw, f.policy.target, &inputs, |_| Ok(&b"x"[..]))?;
    let sealed = f.seal(&raw, pin)?;
    let release = f.open(&sealed)?;
    inputs[3].dependencies.reverse();
    inputs.swap(0, 1);
    assert!(release.matches_inputs(&inputs)?);
    inputs[2].dependencies[0] = 2;
    assert!(!release.matches_inputs(&inputs)?);
    inputs[2].dependencies[0] = 1;
    inputs[1].product.replaceable = true;
    assert!(!release.matches_inputs(&inputs)?);
    inputs[1].product.replaceable = false;
    inputs[1].product.version += 1;
    assert!(!release.matches_inputs(&inputs)?);
    inputs[3].dependencies = vec![1, 1];
    assert!(release.matches_inputs(&inputs).is_err());
    inputs[3].dependencies = vec![4];
    assert!(release.matches_inputs(&inputs).is_err());
    Ok(())
}

#[test]
fn both_modes_bind_the_trusted_identity_and_require_correct_keys() -> Result<()> {
    let (raw, pin) = cook(b"data", true, 1)?;
    for mode in [Protection::Signed, Protection::Encrypted] {
        let f = Fixture::new(mode)?;
        let signed = f.seal(&raw, pin)?;
        let key = f.key.as_deref();
        let p = f.policy;
        let other = if key.is_some() {
            Protection::Signed
        } else {
            Protection::Encrypted
        };
        for bad in [
            Policy { game: 101, ..p },
            Policy { revision: 14, ..p },
            Policy { target: 9, ..p },
            Policy {
                mod_publisher: None,
                ..p
            },
            Policy {
                mod_publisher: Some(p.publisher),
                ..p
            },
            Policy {
                publisher: public_key(&f.mods)?,
                ..p
            },
            Policy {
                protection: other,
                ..p
            },
        ] {
            assert!(Release::open(Cursor::new(&signed), bad, key).is_err());
        }
        let wrong = random_key()?;
        assert!(Release::open(Cursor::new(&signed), p, Some(&wrong)).is_err());
        if key.is_some() {
            assert!(Release::open(Cursor::new(&signed), p, None).is_err());
        }
        assert!(f.open(&raw).is_err());
        assert!(Pack::open(Cursor::new(&signed), pin, 7).is_err());
        assert_eq!(f.open(&signed)?.base_pin(), pin);
        let mut worker = Release::open(Cursor::new(signed), p, key)?.worker(32)?;
        worker.request(&[19])?;
        assert_eq!(worker.wait()?.iter().next().unwrap().1, b"data");
    }
    Ok(())
}

#[test]
fn only_encrypted_releases_have_a_fresh_salt() -> Result<()> {
    let (raw, pin) = cook(b"data", false, 1)?;
    let plain = Fixture::new(Protection::Signed)?;
    let secure = Fixture::new(Protection::Encrypted)?;
    let mut signed = plain.seal(&raw, pin)?;
    let mut encrypted = secure.seal(&raw, pin)?;
    assert!(signed[104..136].iter().all(|&byte| byte == 0));
    assert_eq!(signed, plain.seal(&raw, pin)?);
    assert!(encrypted[104..136].iter().any(|&byte| byte != 0));
    assert_ne!(encrypted[104..136], secure.seal(&raw, pin)?[104..136]);

    // Re-sign both headers so signature rejection cannot mask a missing mode check.
    signed[104..136].swap_with_slice(&mut encrypted[104..136]);
    for (fixture, mut bytes) in [(&plain, signed), (&secure, encrypted)] {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&*fixture.signing)
            .expect("valid signing seed");
        let signature = pair.sign(&bytes[..168]);
        bytes[168..232].copy_from_slice(signature.as_ref());
        let Err(error) = fixture.open(&bytes) else {
            panic!("accepted salt for the wrong mode");
        };
        assert!(error.to_string().contains("protection mode"), "{error}");
    }
    Ok(())
}

#[test]
fn damaged_header_data_tags_and_tail_are_rejected() -> Result<()> {
    let (raw, pin) = cook(&vec![4; PAGE + 7], false, 1)?;
    for mode in [Protection::Signed, Protection::Encrypted] {
        let f = Fixture::new(mode)?;
        let signed = f.seal(&raw, pin)?;
        for at in [
            0,
            8,
            12,
            24,
            32,
            40,
            72,
            104,
            136,
            168,
            231,
            232,
            232 + PAGE,
            signed.len() - 1,
        ] {
            let mut wrong = signed.clone();
            wrong[at] ^= 1;
            assert!(f.open(&wrong).and_then(|mut x| x.verify()).is_err(), "{at}");
        }
        for n in [0, 231, signed.len() - 1] {
            assert!(f.open(&signed[..n]).is_err());
        }
        let mut longer = signed;
        longer.push(0);
        assert!(f.open(&longer).is_err());
    }
    Ok(())
}

struct Counted {
    data: Cursor<Vec<u8>>,
    count: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.data.read(buf)?;
        self.count.set(self.count.get() + n);
        Ok(n)
    }
}

impl Seek for Counted {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.data.seek(pos)
    }
}

#[test]
fn independent_file_keys_and_bounded_reads_do_not_mask_corruption() -> Result<()> {
    let f = Fixture::new(Protection::Encrypted)?;
    let mut bytes = vec![68; 8 * PAGE];
    bytes[..16].copy_from_slice(b"example-material");
    let (raw, pin) = cook(&bytes, false, 1)?;
    let mut sealed = f.seal(&raw, pin)?;
    let other = f.seal(&raw, pin)?;
    assert_ne!(sealed[232..232 + PAGE], other[232..232 + PAGE]);
    assert!(!sealed.windows(16).any(|window| window == &bytes[..16]));
    assert!(!sealed.windows(8).any(|window| window == b"TVPACK01"));
    // A complete, valid ciphertext page from a second publication is still foreign.
    let at = 232 + 5 * (PAGE + 16);
    sealed[at..at + PAGE + 16].copy_from_slice(&other[at..at + PAGE + 16]);
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let source = Counted {
        data: Cursor::new(sealed),
        count: count.clone(),
    };
    let mut release = Release::open(source, f.policy, f.key.as_deref())?;
    assert!(count.get() < PAGE);
    let start = count.get();
    assert!(release.window(19, 0, 1, PAGE - 1).is_err());
    assert_eq!(count.get(), start);
    assert_eq!(release.window(19, 0, 16, PAGE)?.bytes(), &bytes[..16]);
    assert_eq!(count.get() - start, PAGE + 16);
    assert_eq!(
        release.window(19, (PAGE - 1) as u64, 2, PAGE * 2)?.bytes(),
        &[68, 68]
    );
    assert!(release.window(19, (5 * PAGE) as u64, 1, PAGE).is_err());
    assert!(release.load(&[19], bytes.len()).is_err());
    assert!(release.verify().is_err());
    assert_eq!(release.window(19, 0, 1, PAGE)?.bytes(), &bytes[..1]);
    Ok(())
}

#[test]
fn overlay_authorization_binds_role_parent_key_and_physical_size() -> Result<()> {
    let (base, pin) = cook(b"first", true, 1)?;
    let (data, id) = cook(b"second", false, 1)?;
    for mode in [Protection::Signed, Protection::Encrypted] {
        let mut f = Fixture::new(mode)?;
        let main = f.seal(&base, pin)?;
        let key = f.key.as_deref();
        let mut reader = f.open(&main)?;
        let mut layer = Cursor::new(Vec::new());
        f.publisher(true)
            .seal_mod(Cursor::new(&data), id, pin, &mut layer)?;
        let layer = layer.into_inner();
        assert!(f.open(&layer).is_err());
        let size = layer.len() as u64;
        assert!(
            reader
                .mount_mod(Cursor::new(&layer), key, size - 1)
                .is_err()
        );
        assert_eq!(reader.mod_pin(), None);
        reader.mount_mod(Cursor::new(&layer), key, size)?;
        assert_eq!(reader.mod_pin(), Some(id));
        reader.verify()?;
        assert!(reader.mount_mod(Cursor::new(&main), key, u64::MAX).is_err());
        let mut wrong = Cursor::new(Vec::new());
        f.publisher(true)
            .seal_mod(Cursor::new(&data), id, id, &mut wrong)?;
        assert!(
            reader
                .mount_mod(Cursor::new(wrong.get_ref()), key, size)
                .is_err()
        );
        let bad = cook(b"invalid kind", false, 2)?;
        let mut wrong_kind = Cursor::new(Vec::new());
        f.publisher(true)
            .seal_mod(Cursor::new(bad.0), bad.1, pin, &mut wrong_kind)?;
        assert!(
            reader
                .mount_mod(Cursor::new(wrong_kind.get_ref()), key, size)
                .is_err()
        );
        assert_eq!(reader.window(19, 0, 6, 8)?.bytes(), b"second");
        reader.unmount_mod();
        assert_eq!(reader.mod_pin(), None);
        assert_eq!(reader.window(19, 0, 5, 8)?.bytes(), b"first");
        f.policy.mod_publisher = None;
        let disabled = f.seal(&base, pin)?;
        assert!(
            f.open(&disabled)?
                .mount_mod(Cursor::new(&layer), key, size)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn writer_refuses_mistaken_keys_dirty_destinations_and_bad_sources() -> Result<()> {
    let f = Fixture::new(Protection::Encrypted)?;
    let (raw, pin) = cook(b"sample", false, 4)?;
    let mut dirty = Cursor::new(vec![1]);
    assert!(
        f.publisher(false)
            .seal(Cursor::new(&raw), pin, &mut dirty)
            .is_err()
    );
    assert_eq!(*dirty.get_ref(), [1]);
    let mut empty = Cursor::new(Vec::new());
    assert!(
        f.publisher(true)
            .seal(Cursor::new(&raw), pin, &mut empty)
            .is_err()
    );
    assert!(
        f.publisher(false)
            .seal(Cursor::new(&raw), hash(b""), &mut empty)
            .is_err()
    );
    for bad in [
        None,
        Some(&*f.signing),
        Some(&*f.mods),
        Some(&f.policy.publisher),
        Some(&[0; 32]),
    ] {
        let mut publisher = f.publisher(false);
        publisher.content_key = bad;
        assert!(publisher.seal(Cursor::new(&raw), pin, &mut empty).is_err());
    }
    assert!(empty.get_ref().is_empty());
    Ok(())
}
