//! Verify individual stored ranges against an externally authenticated manifest.
use crate::{Identity, MAX_PAYLOAD, Status, Store, hex, object, parse_object, read_bounded, store};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

mod demand;
mod index;
pub use index::index;

const MAX_MANIFEST: usize = 1 << 20;
const MAX_CHUNKS: usize = 4096;
const MAX_CHUNK_BYTES: u64 = 64 << 20;
const BUFFER_BYTES: usize = 64 << 10;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Common,
    Client,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    CommonData,
    MeshPage,
    MaterialMip,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Codec {
    Raw,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Chunk {
    id: String,
    #[serde(deserialize_with = "crate::string_enum")]
    kind: Kind,
    offset: u64,
    #[serde(deserialize_with = "crate::string_enum")]
    codec: Codec,
    decoded_bytes: u64,
    #[serde(deserialize_with = "object")]
    stored: Identity,
}

#[derive(Deserialize, Serialize)]
#[serde(transparent)]
struct NamedChunk(#[serde(deserialize_with = "object")] Chunk);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    #[serde(deserialize_with = "crate::string_enum")]
    target: Target,
    #[serde(deserialize_with = "object")]
    source: Identity,
    chunks: Vec<NamedChunk>,
}

/// An experimental raw range manifest whose exact JSON bytes were authenticated.
pub struct Manifest {
    digest: String,
    document: Document,
}

#[derive(Debug, Serialize)]
pub struct Fetch {
    pub manifest_digest: String,
    pub source_expected: Identity,
    pub target: Target,
    pub id: String,
    pub kind: Kind,
    pub offset: u64,
    pub stored: Identity,
    pub status: Status,
    pub transferred_bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct RangeHash {
    pub source_bytes: u64,
    pub offset: u64,
    pub stored: Identity,
}

impl Manifest {
    /// `expected` is a BLAKE3-256 digest supplied by the caller's trusted channel.
    pub fn open(path: &Path, expected: &str) -> Result<Self> {
        Self::parse(&read_bounded(&local_path(path)?, MAX_MANIFEST)?, expected)
    }

    pub fn parse(data: &[u8], expected: &str) -> Result<Self> {
        ensure!(
            data.len() <= MAX_MANIFEST,
            "Range manifest exceeds the byte limit"
        );
        ensure!(
            expected.len() == 64 && expected.bytes().all(hex),
            "Expected manifest digest must be 64 lowercase hex characters"
        );
        ensure!(
            blake3::hash(data) == blake3::Hash::from_hex(expected)?,
            "Range manifest digest mismatch"
        );
        let mut document: Document = parse_object(data).context("Invalid range manifest JSON")?;
        document.validate()?;
        Ok(Self {
            digest: expected.to_owned(),
            document,
        })
    }

    /// A verified cache hit does not need to open the source file.
    pub fn fetch(&self, source: &Path, cache: &Store, id: &str) -> Result<Fetch> {
        let chunk = self
            .document
            .chunks
            .iter()
            .map(|c| &c.0)
            .find(|c| c.id == id)
            .context("Unknown range ID")?;
        let (status, transferred_bytes) = if cache.verified_hit(&chunk.stored)? {
            (Status::Existing, 0)
        } else {
            let path = local_path(source)?;
            ensure!(
                !store::within(&path, cache.root()),
                "Range source must be outside the cache"
            );
            let mut input = store::regular(&path).context("Open range source")?;
            let source_bytes = self.document.source.bytes();
            ensure!(
                input.metadata()?.len() == source_bytes,
                "Range source length differs from manifest"
            );
            let bytes = chunk.stored.bytes();
            let (_, status) = cache.publish(|staged| {
                let actual = read_span(&mut input, source_bytes, chunk.offset, bytes, |block| {
                    Ok(staged.write_all(block)?)
                })?;
                ensure!(
                    actual == chunk.stored,
                    "Range digest mismatch for {}",
                    chunk.id
                );
                Ok(actual)
            })?;
            (status, bytes)
        };
        Ok(Fetch {
            manifest_digest: self.digest.clone(),
            source_expected: self.document.source.clone(),
            target: self.document.target,
            id: chunk.id.clone(),
            kind: chunk.kind,
            offset: chunk.offset,
            stored: chunk.stored.clone(),
            status,
            transferred_bytes,
        })
    }
}

fn validate_ranges<'a>(
    version: u32,
    target: Target,
    source: &Identity,
    chunks: impl ExactSizeIterator<Item = (&'a str, Kind, u64, u64)>,
) -> Result<()> {
    ensure!(version == 1, "Range manifest version must be 1");
    source.validate()?;
    ensure!(
        (1..=MAX_CHUNKS).contains(&chunks.len()),
        "Range manifest chunk count out of bounds"
    );
    let mut ids = BTreeSet::new();
    let mut end = 0;
    for (id, kind, offset, bytes) in chunks {
        ensure!(valid_id(id), "Invalid range ID");
        ensure!(ids.insert(id), "Duplicate range ID {id}");
        ensure!(
            (target == Target::Common) == (kind == Kind::CommonData),
            "Range {id} kind is incompatible with target"
        );
        ensure!(offset >= end, "Overlapping range {id}");
        end = end_of_span(source.bytes(), offset, bytes).with_context(|| format!("Range {id}"))?;
    }
    Ok(())
}

impl Document {
    fn validate(&mut self) -> Result<()> {
        self.chunks.sort_unstable_by_key(|c| c.0.offset);
        validate_ranges(
            self.version,
            self.target,
            &self.source,
            self.chunks
                .iter()
                .map(|NamedChunk(c)| (c.id.as_str(), c.kind, c.offset, c.stored.bytes())),
        )?;
        let mut lengths = BTreeMap::from([(self.source.digest(), self.source.bytes())]);
        for NamedChunk(chunk) in &self.chunks {
            chunk
                .stored
                .validate()
                .with_context(|| format!("Range {} identity", chunk.id))?;
            match chunk.codec {
                Codec::Raw => ensure!(
                    chunk.decoded_bytes == chunk.stored.bytes(),
                    "Raw range {} decoded length differs",
                    chunk.id
                ),
            }
            ensure!(
                chunk.stored.bytes() != self.source.bytes() || chunk.stored == self.source,
                "Range {} covers the whole source but has a different identity",
                chunk.id
            );
            if let Some(length) = lengths.insert(chunk.stored.digest(), chunk.stored.bytes()) {
                ensure!(
                    length == chunk.stored.bytes(),
                    "Range {} has conflicting stored length",
                    chunk.id
                );
            }
        }
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || (i > 0 && matches!(b, b'-' | b'_' | b'.'))
        })
}

fn local_path(path: &Path) -> Result<PathBuf> {
    let parent = store::directory(path.parent().context("Expected a file parent")?)?;
    Ok(parent.join(path.file_name().context("Expected a file name")?))
}

fn end_of_span(source_bytes: u64, offset: u64, bytes: u64) -> Result<u64> {
    ensure!(
        source_bytes <= MAX_PAYLOAD,
        "Range source exceeds the payload limit"
    );
    ensure!(
        (1..=MAX_CHUNK_BYTES).contains(&bytes),
        "Stored range length out of bounds"
    );
    let end = offset.checked_add(bytes).context("Range end overflow")?;
    ensure!(
        end <= source_bytes,
        "Stored range exceeds the source length"
    );
    Ok(end)
}

/// Authoring helper for a range in a trusted local input.
pub fn hash(source: &Path, offset: u64, bytes: u64) -> Result<RangeHash> {
    let mut file = store::regular(&local_path(source)?)?;
    let source_bytes = file.metadata()?.len();
    let stored = read_span(&mut file, source_bytes, offset, bytes, |_| Ok(()))?;
    Ok(RangeHash {
        source_bytes,
        offset,
        stored,
    })
}

fn read_span(
    input: &mut File,
    source_bytes: u64,
    offset: u64,
    bytes: u64,
    mut use_block: impl FnMut(&[u8]) -> Result<()>,
) -> Result<Identity> {
    end_of_span(source_bytes, offset, bytes)?;
    input.seek(SeekFrom::Start(offset))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0; BUFFER_BYTES.min(bytes as usize)];
    let mut left = bytes;
    while left != 0 {
        let n = left.min(buffer.len() as u64) as usize;
        let block = &mut buffer[..n];
        input.read_exact(block).context("Incomplete stored range")?;
        hasher.update(block);
        use_block(block)?;
        left -= n as u64;
    }
    ensure!(
        input.metadata()?.len() == source_bytes,
        "Range source length changed"
    );
    Identity::new(hasher.finalize().to_hex().to_string(), bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn identity(digest: char, bytes: u64) -> Value {
        json!({"algorithm": "blake3-256", "digest": digest.to_string().repeat(64), "bytes": bytes})
    }

    fn chunk(id: &str, offset: u64, bytes: u64, digest: char) -> Value {
        json!({
            "id": id, "kind": "common_data", "offset": offset, "codec": "raw",
            "decoded_bytes": bytes, "stored": identity(digest, bytes)
        })
    }

    fn document(chunks: Vec<Value>) -> Value {
        json!({"version": 1, "target": "common", "source": identity('0', 128), "chunks": chunks})
    }

    fn authenticated(data: impl AsRef<[u8]>) -> Result<Manifest> {
        let data = data.as_ref();
        Manifest::parse(data, &blake3::hash(data).to_hex())
    }

    fn accept(value: &Value) -> Result<Manifest> {
        authenticated(serde_json::to_vec(value)?)
    }

    fn reject(value: &Value, reason: &str) {
        let Err(error) = accept(value) else {
            panic!("Accepted invalid range manifest");
        };
        assert!(format!("{error:#}").contains(reason), "{error:#}");
    }

    #[test]
    fn authenticated_exact_bytes_and_strict_schema() -> Result<()> {
        let value = document(vec![chunk("a", 64, 4, 'a'), chunk("b", 0, 4, 'b')]);
        let mut data = serde_json::to_vec(&value)?;
        let digest = blake3::hash(&data).to_hex();
        Manifest::parse(&data, &digest)?;
        data.push(b' ');
        assert!(Manifest::parse(&data, &digest).is_err());
        authenticated(&data)?;
        let mut bad = value.clone();
        bad["version"] = json!(2);
        reject(&bad, "version must be 1");
        bad = value.clone();
        bad["chunks"][0]["codec"] = json!("zstd");
        reject(&bad, "Invalid range manifest JSON");
        bad = value.clone();
        bad["chunks"][0]["decoded_bytes"] = json!(5);
        reject(&bad, "decoded length differs");
        bad = value.clone();
        bad["chunks"][0]["kind"] = json!("mesh_page");
        reject(&bad, "kind is incompatible");
        bad = value.clone();
        bad["chunks"][0]["path"] = json!("external.bin");
        reject(&bad, "unknown field");
        bad = value.clone();
        bad["chunks"][0]["stored"]["digest"] = json!("A".repeat(64));
        reject(&bad, "64 lowercase hex");
        bad = value.clone();
        bad["source"]["bytes"] = json!(MAX_PAYLOAD + 1);
        reject(&bad, "exceeds the payload limit");
        bad = value.clone();
        bad["chunks"][0] = json!(["a", "common_data", 64, "raw", 4, identity('a', 4)]);
        reject(&bad, "Invalid range manifest JSON");
        let duplicate = format!("{{\"version\":1,{}", &String::from_utf8(data)?[1..]);
        assert!(authenticated(duplicate).is_err());
        assert!(authenticated(vec![b' '; MAX_MANIFEST + 1]).is_err());
        Ok(())
    }

    #[test]
    fn span_validates_count_sizes_overlaps_and_identities() -> Result<()> {
        accept(&document(vec![
            chunk("b", 8, 4, 'a'),
            chunk("a", 4, 4, 'a'),
        ]))?;
        reject(&document(vec![]), "chunk count out of bounds");
        // Check the count limit directly so the 1 MiB parse limit is independent.
        let entries = (0..=MAX_CHUNKS)
            .map(|i| chunk(&i.to_string(), 0, 1, 'a'))
            .collect();
        let mut doc: Document = serde_json::from_value(document(entries))?;
        assert!(
            doc.validate()
                .unwrap_err()
                .to_string()
                .contains("chunk count")
        );
        reject(
            &document(vec![chunk("a", 0, 0, 'a')]),
            "range length out of bounds",
        );
        reject(
            &document(vec![chunk("a", 0, MAX_CHUNK_BYTES + 1, 'a')]),
            "range length out of bounds",
        );
        reject(
            &document(vec![chunk("a", 127, 2, 'a')]),
            "exceeds the source length",
        );
        reject(
            &document(vec![chunk("a", u64::MAX, 4, 'a')]),
            "Range end overflow",
        );
        reject(
            &document(vec![chunk("a", 4, 5, 'a'), chunk("b", 8, 4, 'b')]),
            "Overlapping range",
        );
        reject(
            &document(vec![chunk("b", 4, 4, 'a'), chunk("a", 4, 4, 'b')]),
            "Overlapping range",
        );
        reject(
            &document(vec![chunk("a", 4, 4, 'a'), chunk("a", 8, 4, 'b')]),
            "Duplicate range ID",
        );
        reject(
            &document(vec![chunk("../a", 0, 4, 'a')]),
            "Invalid range ID",
        );
        reject(&document(vec![chunk("a", 0, 128, '1')]), "whole source");
        reject(
            &document(vec![chunk("a", 0, 12, '0')]),
            "conflicting stored length",
        );
        accept(&document(vec![chunk("all", 0, 128, '0')]))?;
        reject(
            &document(vec![chunk("a", 4, 4, 'a'), chunk("b", 8, 5, 'a')]),
            "conflicting stored length",
        );
        Ok(())
    }
}
