//! Produce a raw sidecar from one sequential read of a pinned local source.
use super::{
    Chunk, Codec, Document, Kind, MAX_MANIFEST, NamedChunk, Target, local_path, validate_ranges,
};
use crate::{Identity, Status, Store, object, parse_object, read_bounded, store};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{io::Write, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    id: String,
    #[serde(deserialize_with = "crate::string_enum")]
    kind: Kind,
    offset: u64,
    bytes: u64,
}

#[derive(Deserialize)]
#[serde(transparent)]
struct NamedSpan(#[serde(deserialize_with = "object")] Span);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    version: u32,
    #[serde(deserialize_with = "crate::string_enum")]
    target: Target,
    #[serde(deserialize_with = "object")]
    source: Identity,
    chunks: Vec<NamedSpan>,
}

/// Build a manifest only after the entire source has matched the layout.
/// Return the identity of its exact JSON bytes in the local store.
pub fn index(layout: &Path, source: &Path, output: &Store) -> Result<(Identity, Status)> {
    let mut plan: Layout = parse_object(&read_bounded(&local_path(layout)?, MAX_MANIFEST)?)
        .context("Invalid range layout JSON")?;
    plan.chunks.sort_unstable_by_key(|s| s.0.offset);
    validate_ranges(
        plan.version,
        plan.target,
        &plan.source,
        plan.chunks
            .iter()
            .map(|NamedSpan(s)| (s.id.as_str(), s.kind, s.offset, s.bytes)),
    )?;
    let input = store::regular(&local_path(source)?)?;
    let mut hash = blake3::Hasher::new();
    let mut chunks = Vec::with_capacity(plan.chunks.len());
    // The disjoint spans are in file order, so only one range hash can
    // carry over to the next input block. Gaps still feed the source hash.
    let source = store::scan(input, Some(&plan.source), |offset, block| {
        let end = offset + block.len() as u64;
        while let Some(NamedSpan(span)) = plan.chunks.get(chunks.len()) {
            if span.offset >= end {
                break;
            }
            let stop = span.offset + span.bytes;
            let first = span.offset.saturating_sub(offset) as usize;
            let last = (stop.min(end) - offset) as usize;
            hash.update(&block[first..last]);
            if stop > end {
                break;
            }
            let stored = Identity::new(hash.finalize().to_hex().to_string(), span.bytes)?;
            chunks.push(NamedChunk(Chunk {
                id: span.id.clone(),
                kind: span.kind,
                offset: span.offset,
                codec: Codec::Raw,
                decoded_bytes: span.bytes,
                stored,
            }));
            hash.reset();
        }
        Ok(())
    })?;
    ensure!(chunks.len() == plan.chunks.len(), "Missing range data");
    let document = Document {
        version: plan.version,
        target: plan.target,
        source,
        chunks,
    };
    let mut bytes = serde_json::to_vec(&document)?;
    bytes.push(b'\n');
    ensure!(
        bytes.len() <= MAX_MANIFEST,
        "Range manifest exceeds the byte limit"
    );
    output.publish(|file| {
        file.write_all(&bytes)?;
        Identity::new(
            blake3::hash(&bytes).to_hex().to_string(),
            bytes.len() as u64,
        )
    })
}
