//! Build distribution packs from an explicit list of already cooked objects.
use crate::{Identity, Store, parse_object, read_bounded, store};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs::File, path::Path};
use taktvale_pack::{
    Hash, Pack, Product,
    build::{self, Input},
};

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct List {
    version: u32,
    target: u32,
    products: Vec<Named>,
}

#[derive(Deserialize, serde::Serialize)]
struct Named(#[serde(deserialize_with = "crate::object")] Row);

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: u32,
    kind: u32,
    version: u32,
    #[serde(deserialize_with = "crate::object")]
    cooked: Identity,
    dependencies: Vec<u32>,
    #[serde(default)]
    replaceable: bool,
}

pub(crate) fn path(file: &Path) -> Result<std::path::PathBuf> {
    let root = store::directory(file.parent().context("Expected directory")?)?;
    Ok(root.join(file.file_name().context("Expected file")?))
}

pub(crate) fn pin(value: &str) -> Result<Hash> {
    ensure!(
        value.len() == 64 && value.bytes().all(crate::hex),
        "Expected lowercase BLAKE3-256"
    );
    Ok(Hash::from_hex(value)?)
}

fn report(pack: &Pack<impl std::io::Read + std::io::Seek>, target: u32, index: Hash) -> Value {
    json!({"ok":true, "target":target, "index_blake3_256":index.to_hex().as_str(),
        "index_bytes":pack.index_bytes(), "products":pack.products().len(),
        "full_verified":true})
}

pub(crate) fn list_bytes(list: &Path) -> Result<Vec<u8>> {
    read_bounded(&path(list)?, 4 << 20)
}

pub(crate) fn inputs(bytes: &[u8]) -> Result<(u32, Vec<Input>)> {
    let list: List = parse_object(bytes).context("Invalid pack list")?;
    ensure!(list.version == 1, "Unsupported pack list version");
    let mut inputs = Vec::new();
    for Named(row) in list.products {
        row.cooked.validate()?;
        inputs.push(Input {
            product: Product {
                id: row.id,
                kind: row.kind,
                version: row.version,
                bytes: row.cooked.bytes(),
                digest: pin(row.cooked.digest())?,
                replaceable: row.replaceable,
            },
            dependencies: row.dependencies,
        });
    }
    Ok((list.target, inputs))
}

#[cfg(feature = "release")]
pub(crate) fn encode(target: u32, inputs: &[Input]) -> Result<Vec<u8>> {
    let mut products = Vec::with_capacity(inputs.len());
    for input in inputs {
        let product = input.product;
        products.push(Named(Row {
            id: product.id,
            kind: product.kind,
            version: product.version,
            cooked: Identity::new(product.digest.to_hex().to_string(), product.bytes)?,
            dependencies: input.dependencies.clone(),
            replaceable: product.replaceable,
        }));
    }
    Ok(serde_json::to_vec(&List {
        version: 1,
        target,
        products,
    })?)
}

pub(crate) fn write(
    store: &Store,
    writer: &mut File,
    target: u32,
    inputs: &[Input],
) -> Result<Hash> {
    build::write(writer, target, inputs, |p| object(store, p))
}

pub(crate) fn object(store: &Store, product: &Product) -> Result<File> {
    store.object(&Identity::new(
        product.digest.to_hex().to_string(),
        product.bytes,
    )?)
}

pub fn build_pack(store: &Store, list: &Path, output: &Path) -> Result<Value> {
    let (target, inputs) = inputs(&list_bytes(list)?)?;
    store::publish_pack(store, output, |writer| {
        let index = write(store, writer, target, &inputs)?;
        let bytes = writer.metadata()?.len();
        let mut pack = Pack::open(writer, index, target)?;
        pack.verify()?;
        let mut summary = report(&pack, target, index);
        summary["file_bytes"] = json!(bytes);
        Ok((index, summary))
    })
}

pub fn check_pack(file: &Path, digest: &str, target: u32) -> Result<Value> {
    let index = pin(digest)?;
    let mut pack = Pack::open(store::regular(&path(file)?)?, index, target)?;
    pack.verify()?;
    Ok(report(&pack, target, index))
}

pub fn window_pack(
    file: &Path,
    digest: &str,
    target: u32,
    budget: usize,
    id: u32,
    offset: u64,
    len: usize,
) -> Result<Value> {
    ensure!(budget <= 256 << 20, "CLI read budget exceeds 256 MiB");
    let mut pack = Pack::open(store::regular(&path(file)?)?, pin(digest)?, target)?;
    let span = pack.window(id, offset, len, budget)?;
    Ok(
        json!({"ok":true,"target":target,"index_blake3_256":digest,"id":id,
        "offset":offset,"length":len,"read_bytes":span.read_bytes(),
        "stored_bytes":span.stored_bytes(),
        "blake3_256":blake3::hash(span.bytes()).to_hex().as_str(),"full_verified":false}),
    )
}

pub fn load_pack(
    file: &Path,
    digest: &str,
    target: u32,
    budget: usize,
    roots: &[u32],
    overlay: Option<(&Path, &str)>,
) -> Result<Value> {
    ensure!(budget <= 256 << 20, "CLI read budget exceeds 256 MiB");
    ensure!(
        (1..=taktvale_pack::MAX_PRODUCTS).contains(&roots.len()) && !roots.contains(&0),
        "Expected one or more nonzero product IDs within the pack limit"
    );
    let mut pack: Pack<File> = Pack::open(store::regular(&path(file)?)?, pin(digest)?, target)?;
    if let Some((file, digest)) = overlay {
        pack.mount_mod(store::regular(&path(file)?)?, pin(digest)?, 256 << 20)?;
    }
    let batch = pack.load(roots, budget)?;
    let products: Vec<_> = batch
        .plan()
        .products()
        .map(|p| {
            json!({"id":p.id, "kind":p.kind, "version":p.version,
               "bytes":p.bytes, "blake3_256":p.digest.to_hex().as_str()})
        })
        .collect();
    Ok(json!({"ok":true, "target":target, "products":products,
        "index_blake3_256":digest, "mod_index_blake3_256":overlay.map(|(_, pin)|pin),
        "batch_bytes":batch.plan().bytes(), "batch_reads":batch.plan().reads(),
        "stored_bytes":batch.plan().stored_bytes(),
        "full_verified":false}))
}
