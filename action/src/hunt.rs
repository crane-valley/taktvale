//! Four cooperative seats and a path-sampled opponent in a bounded 3D arena.
mod control;
mod data;
pub mod guardian;
mod phases;
pub use phases::{MAX_CYCLE, MAX_SHIFTS, PhasePlan, Rotation, Shift};
mod strike;
mod transcript;
use crate::space3::{Body, Input, METRE, Point, Solid, Space};
pub use data::*;
use serde::{Deserialize, Serialize};
pub use strike::{Sample, Zones};
pub use transcript::{AttackLog, AttackRecord, PhaseCount, Summary, Transcript};

pub const PLAYERS: usize = 4;
pub const ADVERSARY: u8 = 4;
pub const DODGE_TICKS: u32 = 16;
pub const DODGE_COST: u16 = 23;
pub const REST: u32 = 180;
pub type Aim = [i64; 2];
const NORTH: Aim = [0, -METRE];
const EDGE: i64 = 15 * METRE;
const SPAWNS: [Point; PLAYERS] = [[0, 0, 32768], [-32768, 0, 0], [0, 0, -32768], [32768, 0, 0]];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Json,
    Size,
    Version,
    Ticks,
    Creature,
    PhaseRules,
    PhaseThreshold,
    Cycle,
    Weapon,
    Schedule,
    Input,
    Finished,
    Motion,
}
impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Self::Json => "invalid_hunt",
            Self::Size => "input_limit",
            Self::Version => "hunt_version",
            Self::Ticks => "hunt_ticks",
            Self::Creature => "invalid_creature",
            Self::PhaseRules => "hunt_phase_rules",
            Self::PhaseThreshold => "invalid_phase_thresholds",
            Self::Cycle => "invalid_move_cycle",
            Self::Weapon => "invalid_weapon",
            Self::Schedule => "invalid_schedule",
            Self::Input => "invalid_input",
            Self::Finished => "hunt_finished",
            Self::Motion => "invalid_motion",
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Wait,
    Light,
    Heavy,
    Dodge,
    Jump,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub x: i8,
    pub z: i8,
    pub button: Button,
}
impl Command {
    fn valid(self) -> bool {
        (-1..=1).contains(&self.x) && (-1..=1).contains(&self.z)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Orders {
    pub online: [bool; PLAYERS],
    pub commands: [Command; PLAYERS],
}
impl Default for Orders {
    fn default() -> Self {
        Self {
            online: [true; PLAYERS],
            commands: [Command::default(); PLAYERS],
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Swing {
    pub start: u32,
    pub heavy: bool,
    pub aim: Aim,
    pub hit: u8,
}
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Member {
    pub body: Body,
    pub hp: u16,
    pub stamina: u16,
    pub aim: Aim,
    pub swing: Option<Swing>,
    pub dodge_until: u32,
    pub dodge_ready: u32,
    pub recover_at: u32,
    pub generation: u32,
    pub online: bool,
    pub contributed: bool,
    pub rewards: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Cast {
    pub start: u32,
    /// Move lookup key. Rules 1 and 2 use the cast ordinal, rules 3 a slot.
    pub index: u32,
    pub mark: Point,
    pub hit: u8,
}

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Boss {
    pub at: Point,
    pub hp: u32,
    pub aim: Aim,
    pub cast: Option<Cast>,
    pub next: u32,
    /// Total casts started in this round, including the active cast.
    pub pattern: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Rotation>,
}
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct State {
    pub tick: u32,
    pub round: u32,
    pub rest_until: u32,
    pub boss: Boss,
    pub members: [Member; PLAYERS],
}

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    Crown,
    Shell,
    Body,
}

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Hit {
    pub attacker: u8,
    pub target: u8,
    pub start: u32,
    pub window: u8,
    pub sample: u16,
    pub zone: Zone,
    pub damage: u16,
}
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Reward {
    pub round: u32,
    pub slot: u8,
    pub count: u32,
}
#[derive(Clone, Debug, Default, Serialize, Eq, PartialEq)]
pub struct Events {
    pub departed: Vec<u8>,
    pub joined: Vec<u8>,
    pub dodges: Vec<u8>,
    /// Accepted inputs before hit resolution. Keep historical event bytes unchanged.
    #[serde(skip)]
    pub starts: [Option<Button>; PLAYERS],
    pub strikes: Vec<Hit>,
    pub down: Vec<u8>,
    pub stood: Vec<u8>,
    pub defeat: bool,
    pub rewards: Vec<Reward>,
}
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Sphere {
    pub at: Point,
    pub radius: i64,
}

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Miss,
    Dodged,
    AlreadyHit,
    Hit,
}
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Check {
    pub candidate: Hit,
    pub weapon: Sphere,
    pub hurt: Sphere,
    pub distance_squared: i64,
    pub threshold_squared: i64,
    pub result: Decision,
}
#[derive(Clone)]
pub struct Hunt {
    script: Script,
    space: Space,
    state: State,
    guardian: Option<std::sync::Arc<guardian::Obstacle>>,
}

fn difference(a: Point, b: Point) -> Aim {
    [b[0] - a[0], b[2] - a[2]]
}
fn length2([x, z]: Aim) -> i64 {
    x * x + z * z
}
fn direction(d: Aim, fallback: Aim) -> Aim {
    let n = (length2(d) * 4096).isqrt();
    if n == 0 {
        fallback
    } else {
        d.map(|v| v * METRE * 64 / n)
    }
}

fn base(state: Point, aim: Aim, side: i64, height: i64, reach: i64) -> Point {
    let [x, z] = aim;
    [
        state[0] + (reach * x - side * z) / METRE,
        state[1] + height,
        state[2] + (reach * z + side * x) / METRE,
    ]
}
fn arena() -> Space {
    let mut walls = vec![Solid {
        id: 1,
        min: [-EDGE, -METRE, -EDGE],
        max: [EDGE, 0, EDGE],
    }];
    for axis in [0, 2] {
        for direction in [-1, 1] {
            let mut min = [-EDGE, 0, -EDGE];
            let mut max = [EDGE, 8 * METRE, EDGE];
            min[axis] = direction * EDGE + if direction < 0 { -METRE } else { 0 };
            max[axis] = min[axis] + METRE;
            walls.push(Solid {
                id: walls.len() as u32 + 1,
                min,
                max,
            });
        }
    }
    Space::new(walls).expect("valid arena")
}
impl Hunt {
    pub fn new(mut script: Script) -> Result<Self, Error> {
        script.prepare()?;
        let space = arena();
        let members = SPAWNS.map(|p| Member {
            body: space.spawn(p).expect("valid spawn"),
            hp: 100,
            stamina: 100,
            aim: direction(difference(p, [0; 3]), NORTH),
            swing: None,
            dodge_until: 0,
            dodge_ready: 0,
            recover_at: 0,
            generation: 1,
            online: true,
            contributed: false,
            rewards: 0,
        });
        let state = State {
            tick: 0,
            round: 1,
            rest_until: 0,
            boss: Self::start_boss(&script, 0),
            members,
        };
        Ok(Self {
            script,
            space,
            state,
            guardian: None,
        })
    }
    fn start_boss(script: &Script, tick: u32) -> Boss {
        Boss {
            at: [0; 3],
            hp: script.boss.health,
            aim: [0, METRE],
            cast: None,
            next: tick + u32::from(script.boss.approach),
            pattern: 0,
            rotation: None,
        }
    }
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        Self::new(Script::read(bytes)?)
    }
    pub fn script(&self) -> &Script {
        &self.script
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn space(&self) -> &Space {
        &self.space
    }
    pub fn weapon(&self, heavy: bool) -> &Weapon {
        if heavy {
            &self.script.weapons.heavy
        } else {
            &self.script.weapons.light
        }
    }
    pub fn pattern(&self, index: u32) -> Move {
        let moves = &self.script.boss.moves;
        moves[index as usize % moves.len()]
    }
    pub fn step(&mut self, orders: Orders) -> Result<Events, Error> {
        self.resolve(orders, None)
    }
    pub fn inspect(&mut self, orders: Orders) -> Result<(Events, Vec<Check>), Error> {
        let mut checks = Vec::with_capacity(12);
        let events = self.resolve(orders, Some(&mut checks))?;
        Ok((events, checks))
    }
    fn resolve(&mut self, orders: Orders, trace: Option<&mut Vec<Check>>) -> Result<Events, Error> {
        let mut s = self.state;
        if s.tick >= self.script.ticks {
            return Err(Error::Finished);
        }
        if orders.commands.iter().any(|c| !c.valid()) {
            return Err(Error::Input);
        }
        let mut events = Events::default();
        for (i, m) in s.members.iter_mut().enumerate() {
            if m.online == orders.online[i] {
                continue;
            }
            m.online = orders.online[i];
            if m.online {
                m.generation += 1;
                events.joined.push(i as u8);
            } else {
                events.departed.push(i as u8);
            }
        }
        if s.boss.hp == 0 && self.script.repeat && s.tick >= s.rest_until {
            s.round += 1;
            s.rest_until = 0;
            s.boss = Self::start_boss(&self.script, s.tick);
            for (m, p) in s.members.iter_mut().zip(SPAWNS) {
                *m = Member {
                    body: self.space.spawn(p).map_err(|_| Error::Motion)?,
                    hp: 100,
                    stamina: 100,
                    aim: direction(difference(p, [0; 3]), NORTH),
                    swing: None,
                    dodge_until: 0,
                    dodge_ready: 0,
                    recover_at: 0,
                    contributed: false,
                    ..*m
                }
            }
        }
        if s.boss.hp > 0 {
            self.advance_boss(&mut s);
            self.advance_team(&mut s, orders, &mut events)?;
            self.contacts(&mut s, &mut events, trace);
        }
        s.tick += 1;
        self.state = s;
        Ok(events)
    }
}

#[cfg(test)]
mod tests;
