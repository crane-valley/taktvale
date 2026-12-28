use super::{Command, Error, PLAYERS, PhasePlan};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(any(test, taktvale_suite))]
pub const SAMPLE: &str = include_str!("../../examples/bellback.json");
pub const MAX_TICKS: u32 = 108_000;
pub const MAX_BYTES: usize = 65_536;
pub const MAX_EDITS: usize = 256;
pub const MAX_PATH: usize = 64;
pub const MAX_MOVES: usize = 8;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    Sweep,
    Crash,
    Ripple,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Move {
    pub kind: Pattern,
    pub windup: u16,
    pub active: u16,
    pub recovery: u16,
    pub reach: i64,
    pub radius: i64,
    pub damage: u16,
}

impl Move {
    pub fn duration(self) -> u32 {
        u32::from(self.windup + self.active + self.recovery)
    }
    fn valid(self) -> bool {
        (1..=600).contains(&self.windup)
            && (2..=120).contains(&self.active)
            && (1..=600).contains(&self.recovery)
            && (1..=49152).contains(&self.reach)
            && (1..=12288).contains(&self.radius)
            && (1..=100).contains(&self.damage)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Creature {
    pub health: u32,
    pub pace: i64,
    pub approach: u16,
    pub moves: Vec<Move>,
    #[serde(
        default,
        deserialize_with = "PhasePlan::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub phases: Option<PhasePlan>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Weapon {
    pub windup: u16,
    pub recovery: u16,
    pub cost: u16,
    pub damage: u16,
    pub radius: i64,
    pub path: Vec<[i64; 4]>,
}
impl Weapon {
    pub fn duration(&self) -> u32 {
        u32::from(self.windup + self.recovery) + self.path.len() as u32
    }
    fn valid(&self) -> bool {
        if !(1..=180).contains(&self.windup)
            || !(1..=180).contains(&self.recovery)
            || !(1..=100).contains(&self.cost)
            || !(1..=100).contains(&self.damage)
            || !(1..=8192).contains(&self.radius)
            || !(1..=MAX_PATH).contains(&self.path.len())
        {
            return false;
        }
        let mut previous = 0;
        for &[window, x, y, z] in &self.path {
            if !(1..=8).contains(&window)
                || !(previous..=previous + 1).contains(&window)
                || !(-16384..=16384).contains(&x)
                || !(0..=24576).contains(&y)
                || !(0..=24576).contains(&z)
            {
                return false;
            }
            previous = window;
        }
        true
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Weapons {
    pub light: Weapon,
    pub heavy: Weapon,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Override {
    pub slot: u8,
    pub tick: u32,
    pub ticks: u32,
    pub command: Command,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Offline {
    pub slot: u8,
    pub tick: u32,
    pub ticks: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub format: u8,
    pub rules: u8,
    pub content: u8,
    pub ticks: u32,
    pub repeat: bool,
    pub boss: Creature,
    pub weapons: Weapons,
    pub overrides: Vec<Override>,
    pub offline: Vec<Offline>,
}

fn spans(rows: impl Iterator<Item = (u8, u32, u32)>, ticks: u32) -> bool {
    let mut next = [0; PLAYERS];
    for (slot, t, n) in rows {
        let Some(first) = next.get_mut(usize::from(slot)) else {
            return false;
        };
        if t < *first || t >= ticks || n == 0 || n > ticks - t {
            return false;
        }
        *first = t + n;
    }
    true
}

impl Script {
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::Size);
        }
        let mut spec: Self = serde_json::from_slice(bytes).map_err(|_| Error::Json)?;
        spec.prepare()?;
        Ok(spec)
    }
    pub(super) fn prepare(&mut self) -> Result<(), Error> {
        if !matches!((self.format, self.rules, self.content), (1, 1..=3, 1)) {
            return Err(Error::Version);
        }
        if !(1..=MAX_TICKS).contains(&self.ticks) {
            return Err(Error::Ticks);
        }
        let c = &self.boss;
        if !(1..=1_000_000).contains(&c.health)
            || !(0..=384).contains(&c.pace)
            || !(1..=600).contains(&c.approach)
            || !(1..=MAX_MOVES).contains(&c.moves.len())
            || !c.moves.iter().all(|m| m.valid())
        {
            return Err(Error::Creature);
        }
        match (&c.phases, self.rules) {
            (None, 1 | 2) => {}
            (Some(plan), 3) => plan.check(c)?,
            _ => return Err(Error::PhaseRules),
        }
        if !self.weapons.light.valid() || !self.weapons.heavy.valid() {
            return Err(Error::Weapon);
        }
        if self.overrides.len() > MAX_EDITS || self.offline.len() > MAX_EDITS {
            return Err(Error::Schedule);
        }
        self.overrides.sort_by_key(|e| (e.tick, e.slot));
        self.offline.sort_by_key(|e| (e.tick, e.slot));
        if !self.overrides.iter().all(|e| e.command.valid())
            || !spans(
                self.overrides.iter().map(|e| (e.slot, e.tick, e.ticks)),
                self.ticks,
            )
            || !spans(
                self.offline.iter().map(|e| (e.slot, e.tick, e.ticks)),
                self.ticks,
            )
        {
            return Err(Error::Schedule);
        }
        Ok(())
    }
    pub fn digest(&self) -> String {
        format!("{:x}", Sha256::digest(serde_json::to_vec(self).unwrap()))
    }
}
