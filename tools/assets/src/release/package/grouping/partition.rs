//! Keep whole dependency components together. Prefer their previous group
//! before placing new and displaced components by decreasing footprint.
use super::{Previous, Rules, Tier};
use anyhow::{Context, Result, ensure};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};
use taktvale_pack::{
    MAX_PRODUCTS,
    build::{Input, Layout},
    release::{MAX_GROUPS, Protection, publish::sealed_bytes},
};

pub(super) struct Bin {
    pub(super) tier: Tier,
    pub(super) layout: Layout,
    pub(super) inputs: Vec<Input>,
    pub(super) history: BTreeMap<u32, u8>,
    changed: bool,
}

struct Component {
    bin: Bin,
    preferred: Option<u32>,
}

fn components(
    inputs: Vec<Input>,
    rules: &Rules,
    previous: &Previous,
    protection: Protection,
) -> Result<Vec<Component>> {
    ensure!(
        (1..=MAX_PRODUCTS).contains(&inputs.len()),
        "invalid inventory size"
    );
    let mut remaining = BTreeMap::new();
    let mut graph = BTreeMap::<u32, Vec<u32>>::new();
    for mut input in inputs {
        let id = input.product.id;
        input.dependencies.sort_unstable();
        for &dependency in &input.dependencies {
            graph.entry(id).or_default().push(dependency);
            graph.entry(dependency).or_default().push(id);
        }
        ensure!(
            remaining.insert(id, input).is_none(),
            "duplicate product ID {id}"
        );
    }
    ensure!(
        graph.keys().all(|id| remaining.contains_key(id)),
        "missing dependency"
    );
    let mut hints = BTreeMap::new();
    for (tier, ids) in [
        (Tier::Frequent, &rules.frequent),
        (Tier::Occasional, &rules.occasional),
    ] {
        for id in ids {
            ensure!(
                remaining.contains_key(id) && hints.insert(*id, tier).is_none(),
                "unknown or repeated frequency hint {id}"
            );
        }
    }
    let mut result = Vec::new();
    while let Some((&first, _)) = remaining.first_key_value() {
        let mut queue = vec![first];
        let mut inputs = Vec::new();
        let mut tier = Tier::Stable;
        let mut owners = BTreeSet::new();
        let mut history = BTreeMap::new();
        let mut changed = false;
        while let Some(id) = queue.pop() {
            let Some(input) = remaining.remove(&id) else {
                continue;
            };
            if let Some(links) = graph.remove(&id) {
                queue.extend(links);
            }
            let bits = if let Some(entry) = previous.products.get(&id) {
                owners.insert(entry.group);
                let edit = entry.input.product != input.product
                    || entry.input.dependencies != input.dependencies;
                changed |= edit;
                (entry.events << 1) | u8::from(edit)
            } else {
                changed = true;
                0
            };
            tier = tier
                .max(Tier::observed(bits))
                .max(*hints.get(&id).unwrap_or(&Tier::Stable));
            history.insert(id, bits);
            inputs.push(input);
        }
        inputs.sort_unstable_by_key(|i| i.product.id);
        let layout = Layout::measure(&inputs)
            .with_context(|| format!("dependency component starting at product {first}"))?;
        let size = sealed_bytes(layout, protection);
        ensure!(
            size <= rules.max_group_bytes,
            "component starting at product {first} needs {size} sealed bytes"
        );
        let preferred = if owners.len() == 1 {
            owners.pop_first()
        } else {
            None
        };
        result.push(Component {
            preferred,
            bin: Bin {
                tier,
                layout,
                inputs,
                history,
                changed,
            },
        });
    }
    Ok(result)
}

impl Bin {
    fn fit(&self, part: &Self, max_bytes: u64, protection: Protection) -> Option<Layout> {
        if part.tier != self.tier {
            return None;
        }
        self.layout
            .combined(part.layout)
            .filter(|layout| sealed_bytes(*layout, protection) <= max_bytes)
    }

    fn append(&mut self, part: Self, combined: Layout) {
        self.layout = combined;
        self.inputs.extend(part.inputs);
        self.history.extend(part.history);
        self.changed |= part.changed;
    }
}

fn preserve_intact(parts: &mut [Component], previous: &Previous, limit: u64) {
    let mut untouched = BTreeMap::new();
    for part in parts.iter() {
        if let Some(id) = part.preferred
            && !part.bin.changed
        {
            let (count, tier) = untouched.entry(id).or_insert((0usize, Tier::Stable));
            *count += part.bin.inputs.len();
            *tier = (*tier).max(part.bin.tier);
        }
    }
    // Aging out old edits or revising hints must not force a new seal.
    for part in parts {
        if let Some(id) = part.preferred
            && let Some(&(count, tier)) = untouched.get(&id)
            && previous.groups[&id].count == count
            && previous.groups[&id].bytes <= limit
        {
            part.bin.tier = tier;
        }
    }
}

pub(super) fn plan(
    inputs: Vec<Input>,
    rules: &Rules,
    previous: &Previous,
    protection: Protection,
) -> Result<(u32, BTreeMap<u32, Bin>)> {
    let mut parts = components(inputs, rules, previous, protection)?;
    preserve_intact(&mut parts, previous, rules.max_group_bytes);
    let order = |part: &Bin| (Reverse(part.layout.bytes()), part.inputs[0].product.id);
    parts.sort_unstable_by_key(|part| {
        let moved = part
            .preferred
            .is_some_and(|id| previous.groups[&id].frequency != part.bin.tier);
        (part.bin.changed, moved, order(&part.bin))
    });
    let mut bins = BTreeMap::new();
    let mut pending = Vec::new();
    let limit = rules.max_group_bytes;
    for Component { bin, preferred } in parts {
        let Some(id) = preferred else {
            pending.push(bin);
            continue;
        };
        match bins.entry(id) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(bin);
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                if let Some(joined) = slot.get().fit(&bin, limit, protection) {
                    slot.get_mut().append(bin, joined);
                } else {
                    pending.push(bin);
                }
            }
        }
    }
    for (id, bin) in &mut bins {
        bin.changed |= previous.groups[id].count != bin.inputs.len();
    }
    pending.sort_unstable_by_key(order);
    let mut last = previous.last.max(rules.reserve_through);
    for mut part in pending {
        let best = bins
            .iter()
            .filter(|(_, b)| b.changed || bins.len() >= MAX_GROUPS)
            .filter_map(|(&id, b)| {
                let fit = b.fit(&part, limit, protection)?;
                Some((!b.changed, Reverse(fit.bytes()), id, fit))
            })
            .min_by_key(|(frozen, bytes, id, _)| (*frozen, *bytes, *id));
        if let Some((_, _, id, fit)) = best {
            let bin = bins.get_mut(&id).unwrap();
            bin.append(part, fit);
            bin.changed = true;
        } else {
            ensure!(bins.len() < MAX_GROUPS, "group limit reached");
            last = last.checked_add(1).context("group IDs exhausted")?;
            part.changed = true;
            bins.insert(last, part);
        }
    }
    for bin in bins.values_mut() {
        bin.inputs.sort_unstable_by_key(|i| i.product.id);
    }
    Ok((last, bins))
}
