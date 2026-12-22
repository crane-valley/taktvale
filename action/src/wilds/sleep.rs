//! An opt-in disk-backed route for Ridgewater. Animal steps and all changes
//! of interest use the ordinary world. Only the dormant store differs.
mod cache;
mod pack;
#[cfg(test)]
mod tests;

use super::{Body, Coord, Counts, Plan, World};
use crate::publication::Files;
use cache::Cache;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{io, path::Path};

const MAX_PAGES: usize = 8192;
const INDEX: &str = "wildlife.json";

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn source(world: &World) -> String {
    format!("{:x}", sha2::digest::Output::<Sha256>::from(world.id))
}

fn validate_world(world: &World) -> io::Result<()> {
    if world.stats.loads as usize > MAX_PAGES {
        return Err(invalid("Wildlife page limit"));
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u8,
    slot: usize,
    source: String,
    previous: Option<String>,
    tick: u32,
    counts: Counts,
    schedule: String,
    digest: String,
    pack_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Published {
    state: Index,
    tip: String,
}
impl Index {
    fn tip(&self) -> io::Result<String> {
        Ok(format!(
            "{:x}",
            Sha256::new()
                .chain_update(b"taktvale-wildlife-save-1\0")
                .chain_update(serde_json::to_vec(self)?)
                .finalize()
        ))
    }
}
impl Published {
    fn read(files: &Files, plan: &Plan) -> io::Result<Self> {
        let data = files.read(INDEX, 2048)?;
        let saved: Self = serde_json::from_slice(&data)?;
        let index = &saved.state;
        if index.version != 1
            || index.slot >= pack::PACKS.len()
            || saved.tip != index.tip()?
            || data != serde_json::to_vec(&saved)?
            || index.previous.as_ref().is_some_and(|v| {
                v.len() != 64
                    || !v
                        .bytes()
                        .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            })
        {
            return Err(invalid("Invalid wildlife index"));
        }
        plan.budget(index.tick).map_err(invalid)?;
        Ok(saved)
    }
}

/// Each operation holds the private directory lock through inspection or
/// publication. Read a group without adding that region to active interest.
pub enum Operation<'a> {
    Save(u32),
    Advance { tip: &'a str, stop: u32 },
    Inspect,
    Check,
    Region(Coord),
}

fn step(world: &mut World, cache: &mut Cache<'_>, stop: u32) -> io::Result<()> {
    follow(world, cache, stop, |_| Ok(()))
}

fn follow(
    world: &mut World,
    cache: &mut Cache<'_>,
    stop: u32,
    mut observer: impl FnMut(&World) -> io::Result<()>,
) -> io::Result<()> {
    observer(world)?;
    while world.tick < stop {
        if world.move_travellers().map_err(invalid)? {
            world.refresh_with(cache)?;
            validate_world(world)?;
        }
        world.step_animals();
        observer(world)?;
    }
    Ok(())
}

fn commit(
    files: &Files,
    world: &World,
    cache: &mut Cache<'_>,
    prior: Option<Published>,
) -> io::Result<Published> {
    let slot = prior.as_ref().map_or(0, |s| 1 - s.state.slot);
    let (digest, pack_sha256) = pack::write(files, world, cache, slot)?;
    let state = Index {
        version: 1,
        slot,
        source: source(world),
        previous: prior.map(|s| s.tip),
        tick: world.tick,
        counts: world.stats.clone(),
        schedule: world.schedule(),
        digest,
        pack_sha256,
    };
    let saved = Published {
        tip: state.tip()?,
        state,
    };
    files.publish(INDEX, &serde_json::to_vec(&saved)?)?;
    Ok(saved)
}

fn check(plan: Plan, saved: &Index) -> io::Result<()> {
    let mut oracle = World::new(plan).map_err(invalid)?;
    oracle.advance_to(saved.tick).map_err(invalid)?;
    if oracle.stats != saved.counts
        || oracle.schedule() != saved.schedule
        || oracle.digest() != saved.digest
    {
        return Err(invalid("Wildlife differs from continuous play"));
    }
    Ok(())
}

pub fn run(plan: Plan, dir: &Path, operation: Operation<'_>) -> io::Result<Value> {
    observed(plan, dir, operation, |_| Ok(()))
}

pub(super) fn observed(
    plan: Plan,
    dir: &Path,
    operation: Operation<'_>,
    observer: impl FnMut(&World) -> io::Result<()>,
) -> io::Result<Value> {
    plan.check().map_err(invalid)?;
    if let Operation::Save(stop) | Operation::Advance { stop, .. } = operation {
        plan.budget(stop).map_err(invalid)?;
    }
    let files = Files::acquire(dir, matches!(operation, Operation::Save(_)))?;
    let (mut world, mut cache, prior) = if matches!(operation, Operation::Save(_)) {
        let world = World::new(plan.clone()).map_err(invalid)?;
        let cache = Cache::new(&files, world.seed, world.density);
        (world, cache, None)
    } else {
        let saved = Published::read(&files, &plan)?;
        let (world, cache) = pack::restore(&files, plan.clone(), &saved.state)?;
        (world, cache, Some(saved))
    };
    let start = world.tick;
    let before = world.stats.animal_steps;
    let read = prior.as_ref().map_or(0, |_| pack::length(&world));
    let mut replayed = false;
    let mut checked = false;
    let mut region = Value::Null;
    let saved = match operation {
        Operation::Save(stop) => {
            step(&mut world, &mut cache, stop)?;
            commit(&files, &world, &mut cache, None)?
        }
        Operation::Advance { tip, stop } => {
            let saved = prior.unwrap();
            if saved.state.previous.as_deref() == Some(tip) && stop == world.tick {
                replayed = true;
                saved
            } else {
                if tip != saved.tip || stop <= world.tick {
                    return Err(invalid(
                        "Expected the current wildlife tip and a later boundary",
                    ));
                }
                follow(&mut world, &mut cache, stop, observer)?;
                commit(&files, &world, &mut cache, Some(saved))?
            }
        }
        Operation::Check => {
            let saved = prior.unwrap();
            check(plan, &saved.state)?;
            checked = true;
            saved
        }
        Operation::Region(key) => {
            region = match world.animals(key) {
                Some(animals) => json!({"at":key,"active":true,"animals":animals}),
                None => json!({"at":key,"active":false,"animals":cache.fetch(key)?}),
            };
            prior.unwrap()
        }
        Operation::Inspect => prior.unwrap(),
    };
    let row_bytes = usize::from(world.density) * std::mem::size_of::<Body>();
    Ok(json!({
        "version":1,"ok":true,"tip":saved.tip,"state":saved.state,"from":start,
        "replayed_commit":replayed,"checked":checked,"region":region,
        "active":world.active_len(),"sleeping":cache.len(),"steps":world.stats.animal_steps-before,
        "pages":{"bytes":pack::length(&world),"verified_on_load":read,"bytes_per_region":cache::page_size(world.density)},
        "bodies":{"active_bytes":world.active_len()*row_bytes,"parked_bytes_in_memory_world":cache.len()*row_bytes,"parked_index_bytes":cache.entry_bytes()},
        "replayed_animal_steps":if checked { world.stats.animal_steps } else {0},
        "traffic":cache.traffic
    }))
}
