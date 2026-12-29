//! Plan private pack lists for one trusted, globally numbered inventory.
mod partition;

use super::{
    Hash, MAX_GROUPS, Policy, Protection, hash, install, pack, parse_object, path, read_bounded,
    reserve, store,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    path::{Path, PathBuf},
};
use taktvale_pack::{
    MAX_PRODUCTS,
    build::{Input, Layout},
    release::publish::sealed_bytes,
};

const RECORD: &str = "assignment.json";
pub(super) type Lists = BTreeMap<u32, (PathBuf, Hash)>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rules {
    version: u32,
    game: u64,
    target: u32,
    max_group_bytes: u64,
    #[serde(default)]
    reserve_through: u32,
    #[serde(default)]
    frequent: Vec<u32>,
    #[serde(default)]
    occasional: Vec<u32>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
enum Tier {
    Stable,
    Occasional,
    Frequent,
}

impl Tier {
    fn observed(events: u8) -> Self {
        match events.count_ones() {
            0 => Self::Stable,
            1 | 2 => Self::Occasional,
            _ => Self::Frequent,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    version: u32,
    game: u64,
    target: u32,
    revision: u64,
    encrypted: bool,
    max_group_bytes: u64,
    allocated_through: u32,
    groups: Vec<Named>,
}

#[derive(Deserialize, Serialize)]
struct Named(#[serde(deserialize_with = "crate::object")] Binding);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    id: u32,
    #[serde(deserialize_with = "crate::string_enum")]
    frequency: Tier,
    sealed_bytes: u64,
    list_blake3_256: String,
    history: Vec<(u32, u8)>,
}

struct Prior {
    group: u32,
    input: Input,
    events: u8,
}

struct Occupancy {
    count: usize,
    frequency: Tier,
    bytes: u64,
}

#[derive(Default)]
struct Previous {
    last: u32,
    products: BTreeMap<u32, Prior>,
    groups: BTreeMap<u32, Occupancy>,
    lists: Lists,
}

fn filename(id: u32) -> String {
    format!("group-{id:08x}.json")
}

impl Assignment {
    fn read(root: &Path, policy: Policy, previous: bool) -> Result<Previous> {
        let root = store::directory(root)?;
        let file = read_bounded(&root.join(RECORD), 1 << 20)?;
        let plan: Assignment =
            parse_object(&file).map_err(|_| anyhow::anyhow!("invalid assignment"))?;
        ensure!(
            plan.version == 1
                && plan.game == policy.game
                && plan.target == policy.target
                && plan.encrypted == (policy.protection == Protection::Encrypted)
                && if previous {
                    (1..policy.revision).contains(&plan.revision)
                } else {
                    policy.revision == plan.revision
                },
            "wrong assignment policy or revision"
        );
        ensure!(
            (1..=MAX_GROUPS).contains(&plan.groups.len()),
            "invalid assignment group count"
        );
        let mut state = Previous {
            last: plan.allocated_through,
            ..Previous::default()
        };
        let mut names = vec![RECORD.to_string()];
        for Named(group) in plan.groups {
            let id = group.id;
            ensure!(
                (1..=state.last).contains(&id) && !state.lists.contains_key(&id),
                "invalid assigned group ID"
            );
            let name = filename(id);
            let path = root.join(&name);
            names.push(name);
            let bytes = pack::list_bytes(&path)?;
            let digest = pack::pin(&group.list_blake3_256)?;
            ensure!(
                hash(&bytes) == digest,
                "planned list changed for group {id}"
            );
            let (target, inputs) = pack::inputs(&bytes)?;
            ensure!(
                target == plan.target
                    && inputs.len() == group.history.len()
                    && state.products.len() + inputs.len() <= MAX_PRODUCTS,
                "invalid assigned inventory"
            );
            let layout = Layout::measure(&inputs)?;
            ensure!(
                sealed_bytes(layout, policy.protection) == group.sealed_bytes
                    && group.sealed_bytes <= plan.max_group_bytes,
                "assigned size mismatch for group {id}"
            );
            state.groups.insert(
                id,
                Occupancy {
                    count: inputs.len(),
                    frequency: group.frequency,
                    bytes: group.sealed_bytes,
                },
            );
            for (mut input, (product, events)) in inputs.into_iter().zip(group.history) {
                ensure!(
                    Tier::observed(events) <= group.frequency,
                    "history exceeds group frequency"
                );
                ensure!(
                    input.product.id == product,
                    "history does not match the planned list"
                );
                input.dependencies.sort_unstable();
                let prior = Prior {
                    group: id,
                    input,
                    events,
                };
                ensure!(
                    state.products.insert(product, prior).is_none(),
                    "duplicate assigned product ID"
                );
            }
            state.lists.insert(id, (path, digest));
        }
        install::inventory(&root, names.iter())?;
        Ok(state)
    }
}

pub(super) fn lists(root: &Path, policy: Policy) -> Result<Lists> {
    Ok(Assignment::read(root, policy, false)?.lists)
}

pub(in crate::release) fn command(
    policy: Policy,
    list: &OsStr,
    rules: &OsStr,
    prior: Option<&OsStr>,
    output: &OsStr,
) -> Result<Value> {
    let rules: Rules = parse_object(&read_bounded(&path(Path::new(rules))?, 1 << 20)?)
        .map_err(|_| anyhow::anyhow!("invalid grouping rules"))?;
    ensure!(
        rules.version == 1
            && rules.game == policy.game
            && rules.target == policy.target
            && rules.max_group_bytes > 0,
        "invalid grouping rules or target"
    );
    let (target, inputs) = pack::inputs(&pack::list_bytes(Path::new(list))?)?;
    ensure!(target == policy.target, "wrong inventory target");
    let dest = path(Path::new(output))?;
    let previous = if let Some(prior) = prior {
        let root = store::directory(Path::new(prior))?;
        store::disjoint(&dest, &root)?;
        Assignment::read(&root, policy, true)?
    } else {
        Previous::default()
    };
    let (last, bins) = partition::plan(inputs, &rules, &previous, policy.protection)?;
    let removed: Vec<_> = previous
        .lists
        .keys()
        .filter(|id| !bins.contains_key(id))
        .copied()
        .collect();
    reserve(&dest, |root| {
        let mut assignment = Assignment {
            version: 1,
            game: policy.game,
            target,
            revision: policy.revision,
            encrypted: policy.protection == Protection::Encrypted,
            max_group_bytes: rules.max_group_bytes,
            allocated_through: last,
            groups: Vec::new(),
        };
        let mut same_lists = Vec::new();
        for (id, bin) in bins {
            let bytes = pack::encode(target, &bin.inputs)?;
            let digest = hash(&bytes);
            if previous
                .lists
                .get(&id)
                .is_some_and(|(_, pin)| *pin == digest)
            {
                same_lists.push(id);
            }
            install::write(&root.join(filename(id)), &bytes)?;
            assignment.groups.push(Named(Binding {
                id,
                frequency: bin.tier,
                sealed_bytes: sealed_bytes(bin.layout, policy.protection),
                list_blake3_256: digest.to_hex().to_string(),
                history: bin.history.into_iter().collect(),
            }));
        }
        let record = serde_json::to_vec(&assignment)?;
        install::write(&root.join(RECORD), &record)?;
        let opened = Assignment::read(root, policy, false).context("group plan readback failed")?;
        ensure!(
            read_bounded(&root.join(RECORD), 1 << 20)? == record,
            "assignment changed"
        );
        #[cfg(unix)]
        std::fs::File::open(root)?.sync_all()?;
        Ok(
            json!({"ok":true,"assignment":assignment,"products":opened.products.len(),
            "same_lists":same_lists,"removed":removed,"objects_verified":false}),
        )
    })
}
