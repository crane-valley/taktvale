//! A bounded 60 Hz wildlife simulation. No allocation depends on the map area.
#[cfg(any(taktvale_suite, taktvale_observer))]
pub mod feed;
mod herd;
#[cfg(taktvale_suite)]
mod hike;
#[cfg(any(taktvale_suite, taktvale_observer))]
pub mod network;
#[cfg(taktvale_suite)]
pub mod sleep;
#[cfg(taktvale_suite)]
pub use hike::Hike;
mod view;

use crate::space3::REGION;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
pub use view::{Query, Revision, Snapshot, Versioned};

#[cfg(any(taktvale_suite, taktvale_observer))]
pub const SAMPLE: &str = include_str!("../examples/ridgewater.json");
pub const MAX_INPUT: usize = 65536;
pub const MAX_REPLY: usize = 16384;
pub const MAX_STEPS: u32 = 36000;
pub const MAX_WORK: u64 = 12_000_000;
pub const MAX_PATHS: usize = 32;
pub const MAX_HERD: usize = 64;
pub const MAX_LEGS: usize = 1024;
pub const RADIUS: i32 = 4096;
pub const SIDE: i32 = REGION as i32;
pub type Coord = [i32; 2];
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub version: u8,
    pub seed: u32,
    pub radius: i32,
    pub herd: u8,
    pub ticks: u32,
    pub paths: Vec<Path>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Path {
    pub slot: u8,
    pub start: Coord,
    pub legs: Vec<Leg>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    pub ticks: u32,
    pub step: [i16; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Traveller,
    Hart,
    Hare,
    Boar,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    Rest,
    Walk,
    Flee,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Body {
    pub id: u64,
    pub kind: Kind,
    pub local: Coord,
    pub heading: [i8; 2],
    pub motion: Motion,
}

pub fn region(at: Coord) -> Coord {
    at.map(|v| v.div_euclid(SIDE))
}
fn local(at: Coord) -> Coord {
    at.map(|v| v.rem_euclid(SIDE))
}
fn within(at: Coord, r: i32) -> bool {
    at.into_iter().all(|v| (-r..=r).contains(&v))
}
fn neighbours([x, z]: Coord, r: i32) -> impl Iterator<Item = Coord> {
    (-1..=1)
        .flat_map(move |a| (-1..=1).map(move |b| [x + a, z + b]))
        .filter(move |&c| within(c, r))
}
impl Plan {
    fn prepare(&mut self) -> Result<Sha256> {
        self.check()?;
        self.paths.sort_unstable_by_key(|p| p.slot);
        let mut digest = Sha256::new();
        digest.update(b"taktvale-wilds-1");
        digest.update(serde_json::to_vec(self).unwrap());
        Ok(digest)
    }
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_INPUT {
            return Err("input_limit");
        }
        let p: Self = serde_json::from_slice(bytes).map_err(|_| "invalid_world")?;
        if serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| "invalid_world")?
            != serde_json::json!(p)
        {
            return Err("invalid_world");
        }
        p.check()?;
        Ok(p)
    }
    pub fn check(&self) -> Result<()> {
        if self.version != 1 {
            return Err("world_version");
        }
        if !(1..=RADIUS).contains(&self.radius)
            || !(1..=MAX_HERD).contains(&usize::from(self.herd))
            || !(1..=MAX_STEPS).contains(&self.ticks)
            || !(1..=MAX_PATHS).contains(&self.paths.len())
        {
            return Err("world_limit");
        }
        let mut slots = BTreeSet::new();
        for p in &self.paths {
            if usize::from(p.slot) >= self.paths.len()
                || !slots.insert(p.slot)
                || !(1..=MAX_LEGS).contains(&p.legs.len())
            {
                return Err("invalid_path");
            }
            let mut at = p.start;
            if !within(region(at), self.radius) {
                return Err("outside_world");
            }
            let mut remaining = self.ticks;
            for &Leg { ticks, step } in &p.legs {
                if ticks == 0 || ticks > remaining || step.iter().any(|v| !(-512..=512).contains(v))
                {
                    return Err("invalid_leg");
                }
                remaining -= ticks;
                // At most 36,000 steps from the checked extent fit in i32.
                for (axis, n) in at.iter_mut().zip(step) {
                    *axis += i32::from(n) * ticks as i32;
                }
                if !within(region(at), self.radius) {
                    return Err("outside_world");
                }
            }
            if remaining != 0 {
                return Err("incomplete_path");
            }
        }
        Ok(())
    }
    pub fn budget(&self, ticks: u32) -> Result<()> {
        self.check()?;
        if ticks > self.ticks {
            return Err("invalid_tick");
        }
        if u64::from(ticks) * self.paths.len() as u64 * 9 * u64::from(self.herd) > MAX_WORK {
            return Err("work_limit");
        }
        Ok(())
    }
    pub fn cells(&self) -> u64 {
        (2 * i64::from(self.radius) + 1).unsigned_abs().pow(2)
    }
}

#[derive(Debug)]
struct Walker {
    path: Path,
    at: Coord,
    avatar: Body,
    leg: usize,
    left: u32,
}
impl Walker {
    fn new(path: Path) -> Self {
        let at = path.start;
        let avatar = Body {
            id: u64::from(path.slot) + 1,
            kind: Kind::Traveller,
            local: local(at),
            heading: [0, -1],
            motion: Motion::Rest,
        };
        Self {
            avatar,
            at,
            leg: 0,
            left: path.legs[0].ticks,
            path,
        }
    }
    fn step(&mut self) -> bool {
        let prev = region(self.at);
        let shift = self.path.legs[self.leg].step;
        for (v, d) in self.at.iter_mut().zip(shift) {
            *v += i32::from(d);
        }
        self.avatar.local = local(self.at);
        self.avatar.motion = if shift == [0, 0] {
            Motion::Rest
        } else {
            self.avatar.heading = shift.map(|v| v.signum() as i8);
            Motion::Walk
        };
        self.left -= 1;
        if self.left == 0 {
            self.leg += 1;
            if let Some(next) = self.path.legs.get(self.leg) {
                self.left = next.ticks;
            }
        }
        region(self.at) != prev
    }
}
struct Herd {
    animals: Vec<Body>,
    residents: u32,
    watchers: u32,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    pub loads: u32,
    pub sleeps: u32,
    pub wakes: u32,
    pub crossings: u32,
    pub active_peak: usize,
    pub animal_steps: u64,
    pub flee_steps: u64,
}
trait Dormant {
    type Error;
    fn park(&mut self, key: Coord, animals: Vec<Body>) -> std::result::Result<(), Self::Error>;
    fn wake(&mut self, key: Coord) -> std::result::Result<Option<Vec<Body>>, Self::Error>;
}

impl Dormant for BTreeMap<Coord, Vec<Body>> {
    type Error = std::convert::Infallible;

    fn park(&mut self, key: Coord, animals: Vec<Body>) -> std::result::Result<(), Self::Error> {
        self.insert(key, animals);
        Ok(())
    }
    fn wake(&mut self, key: Coord) -> std::result::Result<Option<Vec<Body>>, Self::Error> {
        Ok(self.remove(&key))
    }
}

pub struct World {
    #[cfg(any(taktvale_suite, taktvale_observer))]
    id: [u8; 32],
    seed: u32,
    radius: i32,
    density: u8,
    tick: u32,
    limit: u32,
    players: Vec<Walker>,
    active: BTreeMap<Coord, Herd>,
    sleeping: BTreeMap<Coord, Vec<Body>>,
    stats: Counts,
    changes: Sha256,
}

impl World {
    pub fn new(mut plan: Plan) -> Result<Self> {
        let changes = plan.prepare()?;
        let mut w = Self {
            #[cfg(any(taktvale_suite, taktvale_observer))]
            id: changes.clone().finalize().into(),
            seed: plan.seed,
            radius: plan.radius,
            density: plan.herd,
            tick: 0,
            limit: plan.ticks,
            players: plan.paths.into_iter().map(Walker::new).collect(),
            active: BTreeMap::new(),
            sleeping: BTreeMap::new(),
            stats: Counts::default(),
            changes,
        };
        w.refresh();
        Ok(w)
    }
    pub fn counts(&self) -> &Counts {
        &self.stats
    }
    pub fn tick(&self) -> u32 {
        self.tick
    }
    pub fn active_len(&self) -> usize {
        self.active.len()
    }
    pub fn sleeping_len(&self) -> usize {
        self.sleeping.len()
    }
    pub fn active_keys(&self) -> impl Iterator<Item = Coord> + '_ {
        self.active.keys().copied()
    }
    pub fn position(&self, slot: u8) -> Option<Coord> {
        self.players.get(usize::from(slot)).map(|p| p.at)
    }
    pub fn avatar(&self, slot: u8) -> Option<Body> {
        self.players.get(usize::from(slot)).map(|p| p.avatar)
    }
    pub fn animals(&self, key: Coord) -> Option<&[Body]> {
        self.active.get(&key).map(|h| h.animals.as_slice())
    }
    pub fn residents(&self, key: Coord) -> Option<impl Iterator<Item = Body> + '_> {
        let mask = self.active.get(&key)?.residents;
        Some(
            self.players
                .iter()
                .enumerate()
                .filter(move |(i, _)| mask & (1 << i) != 0)
                .map(|(_, p)| p.avatar),
        )
    }
    pub fn interest(&self, slot: u8) -> Result<impl Iterator<Item = Coord>> {
        let at = self.position(slot).ok_or("unknown_slot")?;
        Ok(neighbours(region(at), self.radius))
    }
    fn note(&mut self, key: Coord, tag: u8) {
        self.changes.update(self.tick.to_le_bytes());
        self.changes.update([tag]);
        for v in key {
            self.changes.update(v.to_le_bytes());
        }
    }
    fn refresh(&mut self) {
        let mut parked = std::mem::take(&mut self.sleeping);
        let Ok(()) = self.refresh_with(&mut parked);
        self.sleeping = parked;
    }
    fn refresh_with<S: Dormant>(&mut self, parked: &mut S) -> std::result::Result<(), S::Error> {
        let mut needed = BTreeMap::new();
        for (i, p) in self.players.iter().enumerate() {
            let home = region(p.at);
            for k in neighbours(home, self.radius) {
                let (watchers, residents) = needed.entry(k).or_insert((0u32, 0u32));
                *watchers |= 1u32 << i;
                if home == k {
                    *residents |= 1u32 << i;
                }
            }
        }
        let old = std::mem::take(&mut self.active);
        for (k, h) in old {
            if let Some((watchers, residents)) = needed.remove(&k) {
                self.active.insert(
                    k,
                    Herd {
                        watchers,
                        residents,
                        ..h
                    },
                );
            } else {
                self.note(k, 1);
                self.stats.sleeps += 1;
                parked.park(k, h.animals)?;
            }
        }
        for (k, (watchers, residents)) in needed {
            let animals = if let Some(parked) = parked.wake(k)? {
                self.note(k, 2);
                self.stats.wakes += 1;
                parked
            } else {
                self.note(k, 0);
                self.stats.loads += 1;
                herd::populate(k, self.seed, self.density)
            };
            self.active.insert(
                k,
                Herd {
                    animals,
                    residents,
                    watchers,
                },
            );
        }
        self.stats.active_peak = self.stats.active_peak.max(self.active.len());
        Ok(())
    }
    #[cfg(not(taktvale_observer))]
    pub(crate) fn walk_party(&mut self, steps: [[i16; 2]; 4]) -> Result<()> {
        if self.tick >= self.limit || self.players.len() != steps.len() {
            return Err("invalid_control");
        }
        for (p, step) in self.players.iter().zip(steps) {
            if p.path.legs.len() != 1
                || step.iter().any(|v| v.unsigned_abs() > 512)
                || !within(
                    region([p.at[0] + i32::from(step[0]), p.at[1] + i32::from(step[1])]),
                    self.radius,
                )
            {
                return Err("invalid_control");
            }
        }
        for (p, step) in self.players.iter_mut().zip(steps) {
            p.path.legs[0].step = step;
        }
        self.advance()
    }
    fn move_travellers(&mut self) -> Result<bool> {
        if self.tick >= self.limit {
            return Err("end_of_route");
        }
        self.tick += 1;
        let mut moved = 0;
        for p in &mut self.players {
            moved += u32::from(p.step());
        }
        self.stats.crossings += moved;
        Ok(moved != 0)
    }

    pub fn advance(&mut self) -> Result<()> {
        if self.move_travellers()? {
            self.refresh();
        }
        self.step_animals();
        Ok(())
    }

    fn step_animals(&mut self) {
        for (&k, h) in &mut self.active {
            self.stats.animal_steps += h.animals.len() as u64;
            self.stats.flee_steps += herd::advance(k, h, &self.players, self.seed, self.tick);
        }
    }
    pub fn advance_to(&mut self, t: u32) -> Result<()> {
        if !(self.tick..=self.limit).contains(&t) {
            return Err("invalid_tick");
        }
        while self.tick < t {
            self.advance()?;
        }
        Ok(())
    }
    pub fn schedule(&self) -> String {
        format!("{:x}", self.changes.clone().finalize())
    }
    fn hash_travellers(&self) -> Sha256 {
        let mut h = self.changes.clone();
        h.update(self.tick.to_le_bytes());
        for p in &self.players {
            for v in p.at {
                h.update(v.to_le_bytes());
            }
            view::hash_body(&mut h, &p.avatar);
        }
        h
    }
    fn hash_group(h: &mut Sha256, k: Coord, animals: &[Body], mode: u8) {
        h.update([mode]);
        for v in k {
            h.update(v.to_le_bytes());
        }
        for a in animals {
            view::hash_body(h, a);
        }
    }
    fn groups(&self) -> impl Iterator<Item = (Coord, &[Body], u8)> {
        self.active
            .iter()
            .map(|(&k, h)| (k, h.animals.as_slice(), 1u8))
            .chain(self.sleeping.iter().map(|(&k, v)| (k, v.as_slice(), 0u8)))
    }

    #[cfg(any(test, not(taktvale_observer)))]
    pub(crate) fn same_replay_state(&self, other: &Self) -> bool {
        self.hash_travellers().finalize() == other.hash_travellers().finalize()
            && self.groups().eq(other.groups())
    }

    pub fn digest(&self) -> String {
        let mut h = self.hash_travellers();
        for (k, animals, mode) in self.groups() {
            Self::hash_group(&mut h, k, animals, mode);
        }
        format!("{:x}", h.finalize())
    }
}

#[cfg(all(test, any(taktvale_suite, taktvale_observer)))]
#[test]
fn replay_comparison_covers_active_and_sleeping_animals() {
    let build = || World::new(Plan::read(SAMPLE.as_bytes()).unwrap()).unwrap();
    let mut a = build();
    let mut b = build();
    let key = a.active_keys().next().unwrap();
    let check = |a: &World, b: &World, equal| {
        assert_eq!(a.same_replay_state(b), equal);
        assert_eq!(a.digest() == b.digest(), equal);
    };
    check(&a, &b, true);
    b.active.get_mut(&key).unwrap().animals[0].id ^= 1;
    check(&a, &b, false);
    for world in [&mut a, &mut b] {
        let animals = world.active.remove(&key).unwrap().animals;
        world.sleeping.insert(key, animals);
    }
    check(&a, &b, false);
    b.sleeping.get_mut(&key).unwrap()[0].id ^= 1;
    check(&a, &b, true);
}
