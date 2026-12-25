//! Emberford links a streamed wildlife world, a shared camp and a single hunt.
#[cfg(taktvale_suite)]
pub mod campaign;
pub mod compose;
#[cfg(taktvale_suite)]
pub mod contact;
#[cfg(taktvale_suite)]
pub mod crew;
mod guide;
mod journal;
pub mod world;
pub use journal::*;
mod field;
mod land;
mod mission;
mod report;
#[cfg(test)]
mod tests;
use crate::{
    hunt,
    wilds::{self, Coord},
};
pub use guide::NAV_BUDGET;
pub use land::*;
pub use mission::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, &'static str>;
pub const M: i32 = crate::space3::METRE as i32;
pub const REACH: i32 = 7 * M / 4;
pub const REPLENISH: u32 = 600;
pub const CELEBRATE: u32 = 100;
pub type Commands = [Input; 4];

fn dist2(a: Coord, b: Coord) -> i64 {
    let sq = |i: usize| i64::from(a[i].abs_diff(b[i])).saturating_pow(2);
    sq(0).saturating_add(sq(1))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Explore,
    Encounter,
    Return,
    Won,
    Frozen,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Camp {
    pub timber: u8,
    pub stone: u8,
    pub berries: u8,
    pub gear: bool,
    pub fire: bool,
    pub seal: bool,
    pub delivered: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Traveler {
    pub at: Coord,
    pub warmth: u8,
    pub job: usize,
    pub corner: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Gathered,
    Forged,
    Built,
    Reached,
    Ate,
    Entered,
    Delivered,
    Nothing,
    Regrowing,
    Full,
    Shortage,
    NeedGear,
    NeedFire,
    NeedParty,
    NeedSeal,
    AlreadyDone,
    NoFood,
    Warm,
}
impl Effect {
    pub fn advances(self) -> bool {
        matches!(
            self,
            Self::Gathered
                | Self::Forged
                | Self::Built
                | Self::Reached
                | Self::Entered
                | Self::Delivered
                | Self::AlreadyDone
        )
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Receipt {
    pub slot: u8,
    pub site: Option<usize>,
    pub effect: Effect,
}
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Events {
    pub actions: Vec<Receipt>,
    pub blocked: [Option<usize>; 4],
    pub combat: Option<hunt::Events>,
    pub returned: bool,
    pub frozen: Option<u8>,
}
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Progress {
    pub gear: Option<u32>,
    pub fire: Option<u32>,
    pub entered: Option<u32>,
    pub defeat: Option<u32>,
    pub returned: Option<u32>,
    pub delivered: Option<u32>,
    pub frozen: Option<u32>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct State {
    pub tick: u32,
    pub stage: Stage,
    pub team: [Traveler; 4],
    pub camp: Camp,
    pub renew: Vec<u32>,
    pub progress: Progress,
}
pub struct Game {
    mission: Mission,
    state: State,
    wildlife: wilds::World,
    hunt: hunt::Hunt,
    routes: Vec<guide::Route>,
    nav_work: u32,
    overrides: [Vec<Span>; 4],
    transcript: Sha256,
    history_row: Vec<u8>,
}
impl Game {
    pub fn new(mut mission: Mission) -> Result<Self> {
        mission.prepare()?;
        let mut budget = NAV_BUDGET;
        let routes = (0..4)
            .map(|i| guide::Route::plan(&mission, i, &mut budget))
            .collect::<Result<Vec<_>>>()?;
        let pack = mission
            .deployment
            .as_ref()
            .map(|order| order.supplies)
            .unwrap_or_default();
        let state = State {
            tick: 0,
            stage: Stage::Explore,
            team: mission.spawn.map(|at| Traveler {
                at: units(at),
                warmth: 100,
                job: 0,
                corner: 0,
            }),
            camp: Camp {
                timber: pack.timber,
                stone: pack.stone,
                berries: pack.berries,
                ..Camp::default()
            },
            renew: vec![0; mission.land.sites.len()],
            progress: Progress::default(),
        };
        let mut overrides: [Vec<Span>; 4] = std::array::from_fn(|_| vec![]);
        for s in &mission.controls {
            overrides[usize::from(s.slot)].push(*s);
        }
        let mut transcript = Sha256::new();
        transcript.update(b"taktvale-frontier-input-events-1");
        Ok(Self {
            wildlife: mission.wildlife()?,
            hunt: mission.encounter()?,
            mission,
            state,
            routes,
            nav_work: NAV_BUDGET - budget,
            overrides,
            transcript,
            history_row: Vec::with_capacity(512),
        })
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn mission(&self) -> &Mission {
        &self.mission
    }
    pub fn wildlife(&self) -> &wilds::World {
        &self.wildlife
    }
    pub fn hunt(&self) -> &hunt::Hunt {
        &self.hunt
    }
    pub fn finished(&self) -> bool {
        self.state.tick >= self.mission.ticks
            || matches!(self.state.stage, Stage::Won | Stage::Frozen)
    }
    pub fn next_site(&self, slot: usize) -> Option<usize> {
        self.routes
            .get(slot)?
            .jobs
            .get(self.state.team[slot].job)
            .map(|j| j.site)
    }
    pub fn next_point(&self, slot: usize) -> Option<Coord> {
        let traveler = self.state.team.get(slot)?;
        self.routes[slot]
            .jobs
            .get(traveler.job)?
            .points
            .get(traveler.corner)
            .copied()
    }
    pub fn agents(&self) -> Commands {
        if self.state.stage == Stage::Encounter {
            return self.hunt.agents().map(Input::from_fight);
        }
        std::array::from_fn(|i| {
            let p = &self.state.team[i];
            if p.warmth <= 52 && self.state.camp.berries > 0 {
                return Input {
                    button: Button::Eat,
                    ..Input::default()
                };
            }
            let Some(job) = self.routes[i].jobs.get(p.job) else {
                return Input::default();
            };
            let [x, z] = job.direction(p.at, p.corner);
            let button = if [x, z] == [0, 0] {
                Button::Use
            } else {
                Button::Wait
            };
            Input { x, z, button }
        })
    }
    pub fn scripted(&self) -> Commands {
        let mut commands = self.agents();
        for (slot, rows) in self.overrides.iter().enumerate() {
            let i = rows.partition_point(|s| s.tick + s.ticks <= self.state.tick);
            if let Some(s) = rows.get(i)
                && s.tick <= self.state.tick
            {
                commands[slot] = s.input;
            }
        }
        commands
    }
    pub fn step(&mut self, inputs: Commands) -> Result<Events> {
        self.resolve(inputs, None)
    }
    pub fn inspect(&mut self, inputs: Commands) -> Result<(Events, Vec<hunt::Check>)> {
        let mut checks = vec![];
        let events = self.resolve(inputs, Some(&mut checks))?;
        Ok((events, checks))
    }
    fn resolve(
        &mut self,
        inputs: Commands,
        checks: Option<&mut Vec<hunt::Check>>,
    ) -> Result<Events> {
        if self.finished() {
            return Err("expedition_ended");
        }
        if !inputs.iter().all(|v| v.valid()) {
            return Err("invalid_control");
        }
        let mut events = Events::default();
        if self.state.stage == Stage::Encounter {
            let orders = hunt::Orders {
                online: [true; 4],
                commands: inputs.map(Input::to_fight),
            };
            let e = if let Some(record) = checks {
                let (events, samples) = self.hunt.inspect(orders).map_err(|e| e.code())?;
                *record = samples;
                events
            } else {
                self.hunt.step(orders).map_err(|e| e.code())?
            };
            if e.defeat {
                self.state.camp.seal = true;
                self.state.progress.defeat = Some(self.state.tick);
            }
            events.combat = Some(e);
            if self
                .state
                .progress
                .defeat
                .is_some_and(|t| self.state.tick >= t + CELEBRATE)
            {
                self.state.stage = Stage::Return;
                self.state.progress.returned = Some(self.state.tick);
                events.returned = true;
            }
        } else {
            self.explore(inputs, &mut events)?;
        }
        // Version 1 hashes consecutive JSON tuples at the pre-increment tick.
        self.history_row.clear();
        serde_json::to_writer(&mut self.history_row, &(self.state.tick, inputs, &events)).unwrap();
        self.transcript.update(&self.history_row);
        self.state.tick += 1;
        Ok(events)
    }
    pub fn advance_to(&mut self, t: u32) -> Result<()> {
        if t < self.state.tick || t > self.mission.ticks {
            return Err("invalid_tick");
        }
        while self.state.tick < t {
            self.step(self.scripted())?;
        }
        Ok(())
    }
    pub fn trace(&self) -> String {
        format!("{:x}", self.transcript.clone().finalize())
    }
    /// Compare the state digest inputs without serializing both parties and all herds.
    /// Source identity and the input history are reported separately.
    pub fn same_replay_state(&self, other: &Self) -> bool {
        self.state() == other.state()
            && self.hunt().state() == other.hunt().state()
            && self.wildlife().same_replay_state(other.wildlife())
    }

    pub fn digest(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"taktvale-frontier-state-1");
        hash.update(serde_json::to_vec(&(&self.state, &self.hunt.state())).unwrap());
        hash.update(self.wildlife.digest());
        format!("{:x}", hash.finalize())
    }
}
