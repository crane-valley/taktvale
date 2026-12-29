//! Author and approve bounded data replacements for one signed catalog group.
use super::{Install, audit, install, reserve};
use crate::{
    pack::{path, pin},
    parse_object, read_bounded, read_file_bounded,
    release::{Keys, keys, policy, text},
    store,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{Cursor, Read, Seek, Write},
    path::Path,
};
use taktvale_pack::{
    Hash, MAX_PRODUCTS, Product,
    build::{self, Input, Layout},
    hash,
    release::{
        Policy, Protection, Release,
        publish::{self, Publisher},
    },
};

const FORMAT: &str = "taktvale.mod-kit.v1";
const REQUEST: &str = "request.json";
const DOCUMENT: usize = 1 << 20;
// Allow for the fixed header and a full kit or request with maximum-width IDs.
const _: () = assert!(1024 + MAX_PRODUCTS * 192 <= DOCUMENT);
const LIMIT: usize = 64 << 20;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Leaf {
    id: u32,
    kind: u32,
    version: u32,
}

impl Leaf {
    fn name(&self) -> String {
        format!("product-{:08x}.bin", self.id)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Kit {
    format: String,
    game: u64,
    target: u32,
    revision: u64,
    group: u32,
    catalog_blake3_256: String,
    parent_blake3_256: String,
    encrypted: bool,
    max_bytes: usize,
    products: Vec<Leaf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Create,
    Review,
    Approve,
}

fn sealed_size(inputs: &[Input], mode: Protection) -> Result<u64> {
    let sealed = publish::sealed_bytes(Layout::measure(inputs)?, mode);
    ensure!(sealed <= LIMIT as u64, "sealed mod exceeds size limit");
    Ok(sealed)
}

#[test]
fn budget_includes_the_sealed_container() {
    let entry = Input {
        product: Product {
            id: 1,
            kind: 2,
            version: 1,
            bytes: (LIMIT - 1) as u64,
            digest: hash(b"layout only"),
            replaceable: false,
        },
        dependencies: Vec::new(),
    };
    for mode in [Protection::Signed, Protection::Encrypted] {
        let err = sealed_size(std::slice::from_ref(&entry), mode).unwrap_err();
        assert_eq!(err.to_string(), "sealed mod exceeds size limit");
    }
}

impl Kit {
    fn open(file: &Path, expected: Hash) -> Result<Self> {
        let data = read_bounded(&path(file)?, DOCUMENT)?;
        ensure!(hash(&data) == expected, "wrong kit digest");
        let kit: Self = parse_object(&data).map_err(|_| anyhow::anyhow!("invalid mod kit"))?;
        ensure!(
            kit.format == FORMAT
                && kit.game != 0
                && kit.target != 0
                && kit.group != 0
                && kit.revision != 0
                && kit.max_bytes == LIMIT
                && (1..=MAX_PRODUCTS).contains(&kit.products.len())
                && kit
                    .products
                    .iter()
                    .all(|p| p.id != 0 && p.kind != 0 && p.version != 0)
                && kit.products.windows(2).all(|w| w[0].id < w[1].id)
                && serde_json::to_vec(&kit)? == data,
            "invalid mod kit"
        );
        pin(&kit.catalog_blake3_256)?;
        pin(&kit.parent_blake3_256)?;
        Ok(kit)
    }

    fn capture(&self, root: &Path, step: Step, keys: &Keys) -> Result<Submission> {
        let submitted = step != Step::Create;
        let mut allowed: BTreeMap<_, _> = self.products.iter().map(|p| (p.name(), p)).collect();
        let mut inputs = Vec::new();
        let mut data = BTreeMap::new();
        let scan = audit::Scan::new(keys);
        let mut remaining = LIMIT;
        for item in fs::read_dir(root)? {
            let name = item?.file_name();
            if submitted && name == REQUEST {
                continue;
            }
            let leaf = name
                .to_str()
                .and_then(|n| allowed.remove(n))
                .context("unexpected replacement file")?;
            let bytes = read_bounded(&root.join(leaf.name()), remaining)?;
            ensure!(!bytes.is_empty(), "empty replacement");
            scan.content(&bytes, true).context("replacement audit")?;
            remaining -= bytes.len();
            inputs.push(Input {
                product: Product {
                    id: leaf.id,
                    kind: leaf.kind,
                    version: leaf.version,
                    bytes: bytes.len() as u64,
                    digest: hash(&bytes),
                    replaceable: false,
                },
                dependencies: Vec::new(),
            });
            if step != Step::Review {
                data.insert(leaf.id, bytes);
            }
        }
        ensure!(!inputs.is_empty(), "missing replacement files");
        inputs.sort_by_key(|input| input.product.id);
        let mode = if self.encrypted {
            Protection::Encrypted
        } else {
            Protection::Signed
        };
        let sealed = sealed_size(&inputs, mode)?;
        let kit = hash(&serde_json::to_vec(self)?).to_hex().to_string();
        let products: Vec<_> = inputs
            .iter()
            .map(|v| {
                let p = v.product;
                Item {
                    id: p.id,
                    kind: p.kind,
                    version: p.version,
                    bytes: p.bytes,
                    blake3_256: p.digest.to_hex().to_string(),
                }
            })
            .collect();
        let request = Request {
            format: "taktvale.mod-request.v1",
            kit_blake3_256: kit,
            products,
        };
        let manifest = serde_json::to_vec(&request)?;
        ensure!(manifest.len() <= DOCUMENT, "request exceeds size limit");
        if submitted {
            ensure!(
                read_bounded(&root.join(REQUEST), DOCUMENT)? == manifest,
                "changed mod request"
            );
        }
        Ok(Submission {
            inputs,
            data,
            request,
            manifest,
            sealed,
        })
    }

    fn export(&self, dest: &Path) -> Result<Value> {
        let bytes = serde_json::to_vec(self)?;
        let digest = hash(&bytes);
        ensure!(bytes.len() <= DOCUMENT, "kit exceeds size limit");
        store::publish_new(dest.parent().context("missing kit parent")?, dest, |out| {
            out.write_all(&bytes)?;
            Ok((
                digest,
                json!({"ok":true,"kit_blake3_256":digest.to_hex().as_str(),
                "group":self.group,"revision":self.revision,"products":self.products.len()}),
            ))
        })
    }
}

#[derive(Serialize)]
struct Request {
    format: &'static str,
    kit_blake3_256: String,
    products: Vec<Item>,
}

#[derive(Serialize)]
struct Item {
    id: u32,
    kind: u32,
    version: u32,
    bytes: u64,
    blake3_256: String,
}

struct Submission {
    inputs: Vec<Input>,
    data: BTreeMap<u32, Vec<u8>>,
    request: Request,
    manifest: Vec<u8>,
    sealed: u64,
}

impl Submission {
    fn review(&self, kit: &Kit) -> Value {
        json!({"ok":true,"game":kit.game,"target":kit.target,"revision":kit.revision,
            "group":kit.group,"encrypted":kit.encrypted,"sealed_bytes":self.sealed,
            "catalog_blake3_256":kit.catalog_blake3_256,
            "request":self.request,"review_blake3_256":hash(&self.manifest).to_hex().as_str()})
    }

    fn approve(self, dest: &Path, expected: Hash, base: &mut Base) -> Result<Value> {
        ensure!(
            hash(&self.manifest) == expected,
            "approval does not match reviewed replacements"
        );
        // Only pack the bounded bytes inspected above. The untrusted submission
        // directory is never consulted again during signing.
        let parent = dest.parent().context("missing mod parent")?;
        let mut raw = store::scratch(parent)?;
        let index = build::write(&mut raw, base.kit.target, &self.inputs, |p| {
            Ok(self
                .data
                .get(&p.id)
                .context("missing replacement")?
                .as_slice())
        })?;
        drop(self.data);
        raw.rewind()?;
        store::publish_new(parent, dest, |out| {
            let publisher = Publisher {
                policy: base.policy,
                seed: &base.keys.signing,
                content_key: base.keys.content.as_deref(),
            };
            publisher.seal_mod(raw, index, base.release.mod_parent(), &mut *out)?;
            ensure!(
                out.metadata()?.len() == self.sealed,
                "unexpected overlay size"
            );
            let (digest, mut report) = base.check(out.try_clone()?, None)?;
            ensure!(
                base.release.mod_pin() == Some(index),
                "unexpected overlay directory"
            );
            report["review_blake3_256"] = json!(expected.to_hex().as_str());
            Ok((digest, report))
        })
    }
}

trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

struct Base {
    policy: Policy,
    keys: Keys,
    kit: Kit,
    release: Release<Box<dyn Source>>,
}

impl Base {
    fn open(profile: &OsStr, installation: &Path, id: &OsStr, signing: bool) -> Result<Self> {
        let policy = policy(profile)?;
        ensure!(policy.mod_publisher.is_some(), "mods disabled");
        let id = text(id)?.parse::<u32>()?;
        let install = Install::open(installation, policy)?;
        let group = install.catalog.group(id).context("unknown catalog group")?;
        let encrypted = policy.protection == Protection::Encrypted;
        let keys = keys(signing, encrypted)?;
        let key = keys.content.as_deref();
        install.verify(key)?;
        let file = store::regular(&install.root.join(group.file_name()))?;
        let source: Box<dyn Source> = Box::new(file);
        let release = install.catalog.open_group(id, source, key)?;
        let mut products: Vec<_> = release
            .products()
            .filter(|p| p.replaceable)
            .map(|p| Leaf {
                id: p.id,
                kind: p.kind,
                version: p.version,
            })
            .collect();
        ensure!(!products.is_empty(), "group has no replaceable data");
        products.sort_by_key(|p| p.id);
        let kit = Kit {
            format: FORMAT.to_owned(),
            game: policy.game,
            target: policy.target,
            revision: policy.revision,
            group: id,
            catalog_blake3_256: install.verified_index()?.0.to_hex().to_string(),
            parent_blake3_256: release.mod_parent().to_hex().to_string(),
            encrypted,
            max_bytes: LIMIT,
            products,
        };
        Ok(Self {
            policy,
            keys,
            kit,
            release,
        })
    }

    fn check(&mut self, mut file: File, expected: Option<Hash>) -> Result<(Hash, Value)> {
        // Verify and mount the same bounded snapshot, even if the file is replaced.
        file.rewind()?;
        let snapshot = read_file_bounded(file, LIMIT)?;
        let bytes = snapshot.len() as u64;
        let digest = hash(&snapshot);
        ensure!(
            expected.is_none_or(|pin| pin == digest),
            "wrong distributed mod digest"
        );
        self.release.mount_mod(
            Box::new(Cursor::new(snapshot)),
            self.keys.content.as_deref(),
            LIMIT as u64,
        )?;
        let pin = self.release.mod_pin().context("missing overlay")?;
        Ok((
            digest,
            json!({"ok":true,"game":self.policy.game,"target":self.policy.target,
            "revision":self.policy.revision,"group":self.kit.group,"encrypted":self.kit.encrypted,
            "catalog_blake3_256":self.kit.catalog_blake3_256,
            "file_bytes":bytes,"file_blake3_256":digest.to_hex().as_str(),
            "index_blake3_256":pin.to_hex().as_str(),"parent_blake3_256":self.kit.parent_blake3_256,
            "full_verified":true}),
        ))
    }
}

fn stream_hash(file: &mut File, bytes: u64) -> Result<Hash> {
    file.rewind()?;
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(file.take(bytes + 1))?;
    ensure!(hasher.count() == bytes, "mod length changed");
    file.rewind()?;
    Ok(hasher.finalize())
}

fn make(kit: &OsStr, digest: &OsStr, source: &OsStr, output: &OsStr) -> Result<Value> {
    let kit = Kit::open(Path::new(kit), pin(text(digest)?)?)?;
    let source = store::directory(Path::new(source))?;
    let dest = path(Path::new(output))?;
    store::disjoint(&dest, &source)?;
    let captured = kit.capture(&source, Step::Create, &keys(false, false)?)?;
    reserve(&dest, |root| {
        let mut names = vec![REQUEST.to_owned()];
        for leaf in &kit.products {
            if let Some(data) = captured.data.get(&leaf.id) {
                let name = leaf.name();
                let file = root.join(&name);
                install::write(&file, data)?;
                ensure!(
                    stream_hash(&mut store::regular(&file)?, data.len() as u64)? == hash(data),
                    "mod payload changed"
                );
                names.push(name);
            }
        }
        let request = root.join(REQUEST);
        install::write(&request, &captured.manifest)?;
        install::inventory(root, names.iter())?;
        ensure!(
            read_bounded(&request, DOCUMENT)? == captured.manifest,
            "mod submission changed"
        );
        Ok(json!({"ok":true,"group":kit.group,"revision":kit.revision,
            "products":captured.inputs.len(),"sealed_bytes":captured.sealed}))
    })
}

fn destination(file: &OsStr, installation: &Path) -> Result<std::path::PathBuf> {
    let dest = path(Path::new(file))?;
    store::disjoint(&dest, installation)?;
    store::new_destination(dest.parent().context("missing parent")?, &dest)
}

pub(in crate::release) fn command(args: &[OsString]) -> Result<Value> {
    match args {
        [op, kit, digest, source, output] if op == "make-mod" => make(kit, digest, source, output),
        [op, profile, root, id, file] if op == "make-mod-kit" => {
            let root = store::directory(Path::new(root))?;
            let dest = destination(file, &root)?;
            Base::open(profile, &root, id, false)?.kit.export(&dest)
        }
        [op, profile, root, id, source, rest @ ..]
            if (op == "review-mod" && rest.is_empty())
                || (op == "approve-mod" && rest.len() == 2) =>
        {
            let root = store::directory(Path::new(root))?;
            let dir = store::directory(Path::new(source))?;
            store::disjoint(&dir, &root)?;
            if let [digest, output] = rest {
                let expected = pin(text(digest)?)?;
                let dest = destination(output, &root)?;
                store::disjoint(&dir, &dest)?;
                let mut base = Base::open(profile, &root, id, true)?;
                let captured = base.kit.capture(&dir, Step::Approve, &base.keys)?;
                captured.approve(&dest, expected, &mut base)
            } else {
                let base = Base::open(profile, &root, id, false)?;
                let captured = base.kit.capture(&dir, Step::Review, &base.keys)?;
                Ok(captured.review(&base.kit))
            }
        }
        [op, profile, root, id, file, digest] if op == "check-mod" => {
            let expected = pin(text(digest)?)?;
            let root = store::directory(Path::new(root))?;
            let file = path(Path::new(file))?;
            store::disjoint(&file, &root)?;
            let file = store::regular(&file)?;
            let mut base = Base::open(profile, &root, id, false)?;
            Ok(base.check(file, Some(expected))?.1)
        }
        _ => anyhow::bail!("invalid mod command"),
    }
}
