//! Packs use the existing world digest order, active keys followed by sleeping
//! keys. Reconstruct the keys and traveller schedule before trusting any row.
use super::{
    Index, MAX_PAGES,
    cache::{Cache, decode, encode, page_size},
    invalid, validate_world,
};
use crate::{
    publication::Files,
    wilds::{Body, Coord, Dormant, Plan, World},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{self, Read, Write},
};

pub(super) const PACKS: [&str; 2] = ["herds-0.bin", "herds-1.bin"];

pub(super) fn length(world: &World) -> u64 {
    u64::from(world.stats.loads) * page_size(world.density) as u64
}

#[derive(Default)]
struct Keys(BTreeSet<Coord>);

impl Dormant for Keys {
    type Error = io::Error;
    fn park(&mut self, key: Coord, _: Vec<Body>) -> io::Result<()> {
        self.0.insert(key);
        Ok(())
    }
    fn wake(&mut self, key: Coord) -> io::Result<Option<Vec<Body>>> {
        Ok(self.0.remove(&key).then(Vec::new))
    }
}

fn rebuild(plan: Plan, index: &Index) -> io::Result<(World, Keys)> {
    let mut world = World::new(plan).map_err(invalid)?;
    let mut keys = Keys::default();
    if super::source(&world) != index.source {
        return Err(invalid("Wrong wildlife plan"));
    }
    // Rebuild masks, path cursors and the running schedule hash. The saved
    // animals replace every placeholder before this world can be stepped.
    while world.tick < index.tick {
        if world.move_travellers().map_err(invalid)? {
            world.refresh_with(&mut keys)?;
            validate_world(&world)?;
        }
        world.stats.animal_steps += world.active_len() as u64 * u64::from(world.density);
    }
    if index.counts.flee_steps > world.stats.animal_steps {
        return Err(invalid("Impossible flight count"));
    }
    world.stats.flee_steps = index.counts.flee_steps;
    if world.stats != index.counts
        || world.schedule() != index.schedule
        || world.active_len() + keys.0.len() != world.stats.loads as usize
    {
        return Err(invalid("Unexpected wildlife schedule"));
    }
    Ok((world, keys))
}

pub(super) fn restore<'a>(
    files: &'a Files,
    plan: Plan,
    index: &Index,
) -> io::Result<(World, Cache<'a>)> {
    let (mut world, keys) = rebuild(plan, index)?;
    let mut file = files
        .reader()
        .open_exact(PACKS[index.slot], length(&world))?;
    let mut packed = Sha256::new();
    let mut state = world.hash_travellers();
    let mut bytes = vec![0; page_size(world.density)];
    let mut cache = Cache::new(files, world.seed, world.density);
    let mut i = 0;
    for (&key, herd) in &mut world.active {
        file.read_exact(&mut bytes)?;
        packed.update(&bytes);
        herd.animals = decode(key, world.seed, world.density, &bytes)?;
        World::hash_group(&mut state, key, &herd.animals, 1);
        i += 1;
    }
    for key in keys.0 {
        file.read_exact(&mut bytes)?;
        packed.update(&bytes);
        let animals = decode(key, world.seed, world.density, &bytes)?;
        World::hash_group(&mut state, key, &animals, 0);
        cache.register(key, i, &bytes);
        i += 1;
    }
    if format!("{:x}", packed.finalize()) != index.pack_sha256
        || format!("{:x}", state.finalize()) != index.digest
    {
        return Err(invalid("Saved wildlife does not match the index"));
    }
    cache.attach(file);
    Ok((world, cache))
}

pub(super) fn write(
    files: &Files,
    world: &World,
    cache: &mut Cache<'_>,
    slot: usize,
) -> io::Result<(String, String)> {
    if world.active_len() + cache.len() != world.stats.loads as usize
        || world.stats.loads as usize > MAX_PAGES
    {
        return Err(invalid("Wrong herd count"));
    }
    let name = PACKS[slot];
    let mut file = files.replace_open(name, &[])?;
    let mut state = world.hash_travellers();
    let mut packed = Sha256::new();
    let mut append = |key, animals: &[Body], mode| -> io::Result<()> {
        if animals.len() != usize::from(world.density) {
            return Err(invalid("Wrong herd width"));
        }
        let bytes = encode(animals);
        file.write_all(&bytes)?;
        packed.update(&bytes);
        World::hash_group(&mut state, key, animals, mode);
        Ok(())
    };
    for (&key, herd) in &world.active {
        append(key, &herd.animals, 1)?;
    }
    #[cfg(test)]
    crate::publication::faults::point(name, "active")?;
    cache.visit(|key, animals| append(key, animals, 0))?;
    file.sync_all()?;
    drop(file);
    #[cfg(test)]
    crate::publication::faults::point(name, "synced")?;
    let readback = files.reader().open_exact(name, length(world))?;
    let expected = packed.finalize();
    let mut actual = Sha256::new();
    io::copy(&mut readback.take(length(world)), &mut actual)?;
    if expected != actual.finalize() {
        return Err(invalid("Wildlife pack readback failed"));
    }
    Ok((format!("{:x}", state.finalize()), format!("{expected:x}")))
}
