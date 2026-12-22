//! Plan the objects a selection still needs from the observed cache state.
use super::{MAX_CHUNKS, Manifest, valid_id};
use crate::{Identity, Store};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Verified,
    Missing,
}

#[derive(Serialize)]
struct Object<'a> {
    identity: &'a Identity,
    state: State,
    ids: Vec<&'a str>,
    representative_id: &'a str,
    representative_offset: u64,
}

impl Manifest {
    /// Estimate missing bytes from the current cache. Concurrent changes can invalidate the result.
    /// The source is never opened, so the result says nothing about its authenticity.
    pub fn demand(&self, cache: &Store, ids: &[&str]) -> Result<Value> {
        ensure!(
            (1..=MAX_CHUNKS).contains(&ids.len()),
            "Requested range count out of bounds"
        );
        let chunks: BTreeMap<_, _> = self
            .document
            .chunks
            .iter()
            .map(|c| (c.0.id.as_str(), &c.0))
            .collect();
        // Validated ranges are nonempty and disjoint, so offsets are unique keys.
        let mut selected = BTreeMap::new();
        for (index, &id) in ids.iter().enumerate() {
            // Rejected IDs are untrusted text, so report only their positions.
            ensure!(valid_id(id), "Invalid range ID at index {index}");
            let chunk = chunks
                .get(id)
                .with_context(|| format!("Unknown range ID at index {index}"))?;
            selected.insert(chunk.offset, *chunk);
        }

        let logical_bytes: u64 = selected.values().map(|c| c.stored.bytes()).sum();
        let (mut verified_bytes, mut missing_bytes) = (0_u64, 0_u64);
        let mut objects: Vec<Object<'_>> = Vec::new();
        let mut positions = BTreeMap::new();
        for chunk in selected.values() {
            let next = objects.len();
            let position = *positions.entry(chunk.stored.digest()).or_insert(next);
            if position == next {
                let hit = cache
                    .verified_hit(&chunk.stored)
                    .with_context(|| format!("Range {}", chunk.id))?;
                let state = if hit {
                    verified_bytes += chunk.stored.bytes();
                    State::Verified
                } else {
                    missing_bytes += chunk.stored.bytes();
                    State::Missing
                };
                objects.push(Object {
                    identity: &chunk.stored,
                    state,
                    ids: Vec::new(),
                    representative_id: &chunk.id,
                    representative_offset: chunk.offset,
                });
            }
            objects[position].ids.push(&chunk.id);
        }

        Ok(json!({
            "ok": true,
            "version": 1,
            "manifest_digest": self.digest,
            "target": self.document.target,
            "source_full_verified": false,
            "requested_ids": ids.len(),
            "unique_ids": selected.len(),
            "logical_bytes": logical_bytes,
            "unique_objects": objects.len(),
            "verified_bytes": verified_bytes,
            "missing_bytes": missing_bytes,
            "objects": objects,
        }))
    }
}
