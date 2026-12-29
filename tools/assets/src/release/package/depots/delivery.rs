//! Validate a single operator observation against two private release trees.
pub(in crate::release) mod addon;
use super::{Access, Build, Policy, Role, parse_object, path, read_bounded};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    path::Path,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    origin: String,
    app: u32,
    #[serde(deserialize_with = "crate::object")]
    before: Snapshot,
    #[serde(deserialize_with = "crate::object")]
    after: Snapshot,
    state: String,
    isolated_remote_update: bool,
    download_bytes: u64,
    expected_download_bytes: u64,
    elapsed_ms: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    revision: u64,
    build: u64,
    catalog_blake3_256: String,
    depots: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
struct Entry(#[serde(deserialize_with = "crate::object")] Mounted);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Mounted {
    id: u32,
    manifest: String,
}

impl Record {
    fn read(file: &OsStr) -> Result<Self> {
        let bytes = read_bounded(&path(Path::new(file))?, 1 << 20)?;
        let record: Self =
            parse_object(&bytes).map_err(|_| anyhow::anyhow!("invalid delivery record"))?;
        record.validate()?;
        Ok(record)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && matches!(self.origin.as_str(), "fixture" | "client"),
            "invalid delivery version or origin"
        );
        ensure!(
            self.state == "complete"
                && self.isolated_remote_update
                && self.download_bytes > 0
                && self.download_bytes == self.expected_download_bytes
                && self.elapsed_ms > 0,
            "expected a complete isolated update with exact counters"
        );
        ensure!(
            self.before.build != 0
                && self.after.build != 0
                && self.before.build != self.after.build,
            "expected distinct nonzero build IDs"
        );
        Ok(())
    }
}

impl Snapshot {
    fn validate(
        &self,
        build: &Build,
        owners: &mut BTreeMap<u64, u32>,
    ) -> Result<BTreeMap<u32, u64>> {
        self.mounts(
            build.policy.revision,
            build.scripts.catalog,
            build.scripts.depots.keys().copied(),
            owners,
        )
    }

    fn mounts(
        &self,
        revision: u64,
        catalog: taktvale_pack::Hash,
        depots: impl Iterator<Item = u32>,
        owners: &mut BTreeMap<u64, u32>,
    ) -> Result<BTreeMap<u32, u64>> {
        ensure!(
            self.revision == revision && self.catalog_blake3_256 == catalog.to_hex().as_str(),
            "delivery catalog mismatch"
        );
        let mut manifests = BTreeMap::new();
        for Entry(mount) in &self.depots {
            let id = mount
                .manifest
                .parse::<u64>()
                .context("invalid manifest ID")?;
            ensure!(
                id != 0 && id.to_string() == mount.manifest,
                "invalid manifest ID"
            );
            ensure!(
                owners
                    .insert(id, mount.id)
                    .is_none_or(|owner| owner == mount.id),
                "manifest assigned to multiple depots"
            );
            ensure!(
                manifests.insert(mount.id, id).is_none(),
                "duplicate mounted depot"
            );
        }
        ensure!(
            manifests.keys().copied().eq(depots),
            "unexpected mounted depots"
        );
        Ok(manifests)
    }
}

fn policies(access: &Access, old: &OsStr, new: &OsStr) -> Result<(Policy, Policy)> {
    let first = access.profile(old)?;
    let second = access.profile(new)?;
    ensure!(
        first.revision < second.revision
            && Policy {
                revision: second.revision,
                ..first
            } == second,
        "expected increasing revisions of one release policy"
    );
    Ok((first, second))
}

pub(in crate::release) fn command(
    access: &Access,
    old: [&OsStr; 3],
    new: [&OsStr; 3],
    file: &OsStr,
) -> Result<Value> {
    let record = Record::read(file)?;
    let (first, second) = policies(access, old[0], new[0])?;
    let keys = access.read(second, Role::Runtime)?;
    let mut before = Build::candidate(first, old[1], old[2])?;
    let mut after = Build::candidate(second, new[1], new[2])?;
    ensure!(
        before.signer == after.signer,
        "different platform signing identities"
    );
    ensure!(
        record.app == before.plan.app
            && record.app == after.plan.app
            && before.plan.primary == after.plan.primary
            && before.plan.isolate_base == after.plan.isolate_base
            && before.optional == after.optional
            && before.scripts.depots.keys().eq(after.scripts.depots.keys()),
        "different app, installation layout or depot sets"
    );
    let mut owners = BTreeMap::new();
    let initial = record.before.validate(&before, &mut owners)?;
    let updated = record.after.validate(&after, &mut owners)?;
    let changed: BTreeSet<_> = after.install.changes(&before.install).cloned().collect();
    let mut changed_depots = Vec::new();
    for (id, names) in &after.scripts.depots {
        let modified =
            before.scripts.depots[id] != *names || names.iter().any(|name| changed.contains(name));
        ensure!(
            modified == (initial[id] != updated[id]),
            "manifest change mismatch for depot {id}"
        );
        if modified {
            changed_depots.push(*id);
        }
    }
    before.inspect(&keys)?;
    after.inspect(&keys)?;
    Ok(json!({
        "ok":true,"remote_verified":false,"full_verified":true,
        "observation":record,"changed_depots":changed_depots,
        "local_update":local_update(&changed,&after.sizes)?,
    }))
}

fn local_update(changed: &BTreeSet<String>, sizes: &super::install::Sizes) -> Result<Value> {
    let mut bytes = 0u64;
    for name in changed {
        bytes += sizes.get(name).context("missing verified file")?;
    }
    Ok(json!({"files":changed,"bytes":bytes}))
}
