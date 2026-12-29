//! Validate one independently delivered add-on against a fixed base.
use super::super::{
    optional::{Pack, base_candidate, selected},
    store,
};
use super::{Access, Record, Role, parse_object, path, policies, read_bounded};
use crate::release::package::addons::requested;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    path::Path,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    version: u32,
    directory: String,
    base_catalog_blake3_256: String,
    base_layout_blake3_256: String,
    #[serde(deserialize_with = "crate::object")]
    delivery: Record,
}

pub(in crate::release) fn command(access: &Access, args: &[OsString]) -> Result<Value> {
    let [
        _,
        base_profile,
        layout,
        base_release,
        kind,
        number,
        first,
        old,
        second,
        new,
        file,
    ] = args
    else {
        anyhow::bail!(
            "expected a base profile, layout and release, kind, ID, two add-on profiles and releases and a record"
        )
    };
    let bytes = read_bounded(&path(Path::new(file))?, 1 << 20)?;
    let record: Observation =
        parse_object(&bytes).map_err(|_| anyhow::anyhow!("invalid add-on delivery record"))?;
    let data = &record.delivery;
    data.validate()?;
    let id = requested(kind, number)?;
    let name = id.directory_name();
    ensure!(
        record.version == 1 && record.directory == name,
        "wrong add-on delivery version or directory"
    );
    let (earlier, later) = policies(access, first, second)?;
    let keys = access.read(later, Role::Runtime)?;
    let old = store::directory(Path::new(old))?;
    let new = store::directory(Path::new(new))?;
    store::disjoint(&old, &new)?;
    let base = base_candidate(base_profile, layout, base_release, &[&old, &new])?;
    ensure!(
        record.base_catalog_blake3_256 == base.scripts.catalog.to_hex().as_str()
            && record.base_layout_blake3_256 == base.scripts.binding.to_hex().as_str()
            && data.app == base.plan.app,
        "delivery base mismatch"
    );
    let depot = selected(&base, &name)?;
    let mut before = Pack::open(&base, id, earlier, &old, false, false)?;
    let mut after = Pack::open(&base, id, later, &new, false, false)?;

    let mut mounted: BTreeSet<_> = base.scripts.depots.keys().copied().collect();
    mounted.insert(depot);
    let mut owners = BTreeMap::new();
    let initial = data.before.mounts(
        earlier.revision,
        before.scripts.catalog,
        mounted.iter().copied(),
        &mut owners,
    )?;
    let updated = data.after.mounts(
        later.revision,
        after.scripts.catalog,
        mounted.iter().copied(),
        &mut owners,
    )?;
    for current in mounted {
        ensure!(
            (current == depot) == (initial[&current] != updated[&current]),
            "manifest change mismatch for depot {current}"
        );
    }
    before.inspect(&keys)?;
    after.inspect(&keys)?;
    base.install.verified_index()?;
    let changed: BTreeSet<_> = after.install.changes(&before.install).cloned().collect();
    Ok(json!({
        "ok":true,"remote_verified":false,"full_verified":true,
        "base_groups_verified":false,"base_code_signature_verified":base.signer.is_some(),
        "base_revision":base.policy.revision,"observation":record,"changed_depots":[depot],
        "local_update":super::local_update(&changed,&after.sizes)?,
    }))
}
