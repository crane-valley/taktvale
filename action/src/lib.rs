//! Fixed-capacity, integer combat for the action sample. One call commits one whole tick.

mod admission;
mod binary;
pub mod camp;
pub mod crossing;
mod frames {
    include!(concat!(env!("OUT_DIR"), "/frames.rs"));
}
pub mod frontier;
pub mod hunt;
mod jobs;
pub mod navigation;
#[cfg(feature = "online-play")]
pub mod online;
pub mod party;
pub mod prediction;
pub mod project;
mod publication;
pub mod replication;
pub mod room3;
mod save;
pub mod session;
pub mod space3;
pub mod wilds;
pub mod wire;
pub mod world;
pub use save::{LoadError, SAVE_BYTES};

use serde::{Deserialize, Serialize};

pub const SLOTS: usize = 4;
pub const MAX_WINDUP: u8 = 8;
pub const EDGE: u8 = 15;
const DAMAGE: u16 = 3;
const CAPACITY: usize = SLOTS * (SLOTS - 1);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Id(pub u8, pub u16);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Player,
    Enemy,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    Attack,
    Dodge,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub actor: Id,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Attack {
    start: u32,
    hit: [Option<u16>; SLOTS],
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Fighter {
    side: Side,
    x: u8,
    y: u8,
    hp: u8,
    // Constant throughout a run and recorded once in the content header.
    #[serde(skip)]
    windup: u8,
    dodge_until: u32,
    attack: Option<Attack>,
}

impl Fighter {
    fn busy(self, tick: u32) -> bool {
        self.attack.is_some() || tick < self.dodge_until
    }

    fn distance(self, other: Self) -> u8 {
        self.x.abs_diff(other.x).max(self.y.abs_diff(other.y))
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Slot {
    generation: u16,
    fighter: Option<Fighter>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Arena {
    tick: u32,
    slots: [Slot; SLOTS],
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Hit {
    pub target: Id,
    pub attacker: Id,
    pub start: u32,
    pub window: u8,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Hit(Hit),
    Death(Id),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Frame {
    pub before: Arena,
    pub commands: Vec<Command>,
    pub events: Vec<Event>,
    pub after: Arena,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    InvalidSpawn,
    StaleId,
    EnemyControlled,
    DuplicateCommand,
    Busy,
    TickLimit,
    CandidateLimit,
}

impl Default for Arena {
    fn default() -> Self {
        Self {
            tick: 0,
            slots: [Slot {
                generation: 1,
                fighter: None,
            }; SLOTS],
        }
    }
}

impl Arena {
    /// Next input tick at this committed boundary.
    pub fn tick(&self) -> u32 {
        self.tick
    }

    pub fn spawn(&mut self, slot: u8, side: Side, x: u8, y: u8, hp: u8) -> Result<Id, Error> {
        self.spawn_with_windup(slot, side, x, y, hp, 1)
    }

    pub fn spawn_with_windup(
        &mut self,
        slot: u8,
        side: Side,
        x: u8,
        y: u8,
        hp: u8,
        windup: u8,
    ) -> Result<Id, Error> {
        if !(1..=MAX_WINDUP).contains(&windup) || (side == Side::Player && windup != 1) {
            return Err(Error::InvalidSpawn);
        }
        let entry = self
            .slots
            .get_mut(usize::from(slot))
            .ok_or(Error::InvalidSpawn)?;
        if entry.generation == 0 || entry.fighter.is_some() || x > EDGE || y > EDGE || hp == 0 {
            return Err(Error::InvalidSpawn);
        }
        entry.fighter = Some(Fighter {
            side,
            x,
            y,
            hp,
            windup,
            dodge_until: 0,
            attack: None,
        });
        Ok(Id(slot, entry.generation))
    }

    fn living(&self) -> impl Iterator<Item = (Id, Fighter)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| slot.fighter.map(|f| (Id(i as u8, slot.generation), f)))
    }

    fn get(&self, id: Id) -> Result<Fighter, Error> {
        self.slots
            .get(usize::from(id.0))
            .filter(|s| s.generation == id.1)
            .and_then(|s| s.fighter)
            .ok_or(Error::StaleId)
    }

    pub fn hp(&self, id: Id) -> Option<u8> {
        self.get(id).ok().map(|f| f.hp)
    }

    pub fn position(&self, id: Id) -> Option<(u8, u8)> {
        self.get(id).ok().map(|f| (f.x, f.y))
    }

    pub fn ready_players(&self) -> impl Iterator<Item = Id> {
        self.living()
            .filter(|(_, f)| f.side == Side::Player && !f.busy(self.tick))
            .map(|(id, _)| id)
    }

    fn bot(&self, enemy: Fighter) -> Option<Action> {
        let (_, target) = self
            .living()
            .filter(|(_, f)| f.side == Side::Player)
            .min_by_key(|(id, f)| (enemy.distance(*f), *id))?;
        Some(if enemy.distance(target) <= 1 {
            Action::Attack
        } else if target.x < enemy.x {
            Action::Left
        } else if target.x > enemy.x {
            Action::Right
        } else if target.y < enemy.y {
            Action::Up
        } else {
            Action::Down
        })
    }

    fn admit(&self, inputs: &[Command]) -> Result<Vec<Command>, Error> {
        let mut actions = [None; SLOTS];
        for &Command { actor, action } in inputs {
            let f = self.get(actor)?;
            if f.side == Side::Enemy {
                return Err(Error::EnemyControlled);
            }
            if f.busy(self.tick) {
                return Err(Error::Busy);
            }
            if actions[usize::from(actor.0)].replace(action).is_some() {
                return Err(Error::DuplicateCommand);
            }
        }
        Ok(self
            .living()
            .filter_map(|(actor, f)| {
                let action = match f.side {
                    Side::Player => actions[usize::from(actor.0)],
                    Side::Enemy if f.attack.is_none() => self.bot(f),
                    Side::Enemy => None,
                }?;
                Some(Command { actor, action })
            })
            .collect())
    }

    pub fn step(&mut self, inputs: &[Command]) -> Result<Frame, Error> {
        let commands = self.admit(inputs)?;
        let mut next = *self;
        next.tick = self.tick.checked_add(1).ok_or(Error::TickLimit)?;
        for cmd in &commands {
            let f = next.slots[usize::from(cmd.actor.0)]
                .fighter
                .as_mut()
                .ok_or(Error::StaleId)?;
            match cmd.action {
                Action::Left => f.x = f.x.saturating_sub(1),
                Action::Right => f.x = f.x.saturating_add(1).min(EDGE),
                Action::Up => f.y = f.y.saturating_sub(1),
                Action::Down => f.y = f.y.saturating_add(1).min(EDGE),
                Action::Attack => {
                    f.attack = Some(Attack {
                        start: self.tick,
                        hit: [None; SLOTS],
                    })
                }
                Action::Dodge => {
                    f.dodge_until = self.tick.checked_add(2).ok_or(Error::TickLimit)?
                }
            }
        }
        let hits = next.candidates(self.tick)?;
        let events = next.resolve(hits)?;
        let frame = Frame {
            before: *self,
            commands,
            events,
            after: next,
        };
        *self = next;
        Ok(frame)
    }

    fn candidates(&self, tick: u32) -> Result<Vec<Hit>, Error> {
        let mut hits = Vec::with_capacity(CAPACITY);
        for (attacker, a) in self.living() {
            let Some(attack) = a.attack else { continue };
            let age = tick.checked_sub(attack.start).ok_or(Error::TickLimit)?;
            let windup = u32::from(a.windup);
            if age < windup {
                continue;
            }
            for (target, b) in self.living() {
                if a.side != b.side && a.distance(b) <= 1 && tick >= b.dodge_until {
                    if hits.len() == CAPACITY {
                        return Err(Error::CandidateLimit);
                    }
                    hits.push(Hit {
                        target,
                        attacker,
                        start: attack.start,
                        window: u8::from(age == windup + 2),
                    });
                }
            }
        }
        Ok(hits)
    }

    fn resolve(&mut self, mut hits: Vec<Hit>) -> Result<Vec<Event>, Error> {
        if hits.len() > CAPACITY {
            return Err(Error::CandidateLimit);
        }
        hits.sort_unstable();
        let mut events = Vec::new();
        let mut damage = [0u16; SLOTS];
        for hit in hits {
            let i = usize::from(hit.target.0);
            let attack = self.slots[usize::from(hit.attacker.0)]
                .fighter
                .as_mut()
                .and_then(|a| a.attack.as_mut())
                .ok_or(Error::StaleId)?;
            if attack.hit[i].replace(hit.target.1) == Some(hit.target.1) {
                continue;
            }
            damage[i] = damage[i].checked_add(DAMAGE).ok_or(Error::CandidateLimit)?;
            events.push(Event::Hit(hit));
        }
        for (i, (slot, amount)) in self.slots.iter_mut().zip(damage).enumerate() {
            let Some(f) = &mut slot.fighter else { continue };
            f.hp = u16::from(f.hp).saturating_sub(amount) as u8;
            if f.hp == 0 {
                events.push(Event::Death(Id(i as u8, slot.generation)));
                slot.fighter = None;
                // Generation zero is a tombstone. Reusing the last ID would revive stale commands.
                slot.generation = slot.generation.checked_add(1).unwrap_or(0);
            } else if let Some(a) = &mut f.attack {
                let age = self.tick.checked_sub(a.start).ok_or(Error::TickLimit)?;
                let second = u32::from(f.windup) + 2;
                if age == second {
                    a.hit = [None; SLOTS];
                } else if age == second + 1 {
                    f.attack = None;
                }
            }
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests;
