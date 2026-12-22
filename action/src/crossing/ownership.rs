//! Replay a bounded crossing with checked, single-writer ownership of actors and loads.
use super::*;
use serde_json::{Value, json};
use space3::{Displacement, LocalTick, Position, TickSpan, WorldTick};
use std::path::Path;

mod ledger;
mod pages;
mod report;
pub use ledger::{Bundle, Resident, Stock};
pub use report::{Handoff, Inventory, LocationIndex, MAX_HANDOFF, PLACEMENT};
mod store;
pub use store::regions::watch;
#[cfg(test)]
mod tests;
pub use crate::jobs::Delivery;
use ledger::Ledger;
use pages::Cache;

pub const MAX_CONFIG: usize = 1024;
const FORMAT: u16 = 1;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    region: [i32; 3],
    local: [u32; 3],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    version: u16,
    anchor: Anchor,
    first_tick: String,
    cell_metres: u8,
}

#[derive(Clone, Copy)]
struct Grid {
    anchor: Position,
    span: TickSpan,
    edge: i64,
}

pub type Cell = [i64; 2];

impl Grid {
    fn new(config: &Config, mission: &Mission) -> io::Result<Self> {
        let first = config
            .first_tick
            .parse::<u64>()
            .map_err(|_| invalid("Expected decimal first tick"))?;
        if config.version != FORMAT
            || first.to_string() != config.first_tick
            || !matches!(config.cell_metres, 1 | 2 | 4 | 8 | 16)
        {
            return Err(invalid("Unsupported ownership version, epoch or cell size"));
        }
        let anchor = Position::from_parts(config.anchor.region, config.anchor.local)
            .map_err(|_| invalid("Invalid ownership anchor"))?;
        let span = TickSpan::new(WorldTick(first), LocalTick(0)..LocalTick(mission.ticks()))
            .ok_or_else(|| invalid("Crossing exceeds the world clock"))?;
        let grid = Self {
            anchor,
            span,
            edge: i64::from(config.cell_metres) * METRE,
        };
        // Reserve the full playable volume and every possible replacement before turn zero.
        let floor = mission.floor;
        grid.place([
            floor.min[0] - space3::RADIUS,
            floor.min[1],
            floor.min[2] - space3::RADIUS,
        ])?;
        grid.place([
            floor.max[0] + space3::RADIUS,
            space3::HEIGHT,
            floor.max[2] + space3::RADIUS,
        ])?;
        let plan = &mission.plan;
        for item in [plan.tree, plan.log, plan.shelter] {
            grid.place(item.min)?;
            grid.place(item.max)?;
        }
        Ok(grid)
    }

    fn place(self, point: Point) -> io::Result<Position> {
        self.anchor
            .checked_offset(Displacement(point))
            .map_err(|_| invalid("Crossing exceeds world bounds"))
    }

    fn tick(self, boundary: u32) -> io::Result<String> {
        if LocalTick(boundary) == self.span.local_inputs().end {
            return Ok(self.span.end_world().0.to_string());
        }
        self.span
            .world_tick(LocalTick(boundary))
            .map(|t| t.0.to_string())
            .ok_or_else(|| invalid("Invalid ownership boundary"))
    }

    fn cell(self, at: Position) -> Cell {
        let [x, _, z] = at.world();
        [x.div_euclid(self.edge), z.div_euclid(self.edge)]
    }

    fn origin(self, cell: Cell) -> io::Result<Position> {
        Position::new([
            cell[0] * self.edge,
            self.anchor.world()[1],
            cell[1] * self.edge,
        ])
        .map_err(|_| invalid("Invalid owner origin"))
    }
}

#[derive(Clone, Copy)]
pub struct Schedule {
    pub host: Host,
    pub workers: u8,
    pub delivery: Delivery,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            host: Host::Offline,
            workers: 0,
            delivery: Delivery::Direct,
        }
    }
}

pub enum Operation<'a> {
    Run,
    Trace {
        first: u32,
        count: u32,
    },
    Create {
        dir: &'a Path,
        stop: u32,
    },
    Advance {
        dir: &'a Path,
        tip: &'a str,
        stop: u32,
    },
    Inspect(&'a Path),
    Resume(&'a Path),
}

pub struct Trial {
    mission: Mission,
    inputs: Vec<[Action; 4]>,
    grid: Grid,
    config: Config,
    identity: [u8; 32],
}

impl Trial {
    pub fn read(source: &[u8], config: &[u8]) -> io::Result<Self> {
        if config.len() > MAX_CONFIG || source.len() > MAX_TAKE_BYTES {
            return Err(invalid("Ownership input too large"));
        }
        if serde_json::from_slice::<serde_json::Value>(source)?
            .get("inputs")
            .is_some()
        {
            Self::from_take(Take::read(source)?, config)
        } else {
            Self::from_guide(Mission::read(source)?, config)
        }
    }

    pub fn from_guide(mission: Mission, config: &[u8]) -> io::Result<Self> {
        let inputs = mission.turns.clone();
        Self::prepare(mission, inputs, config)
    }

    pub fn from_take(take: Take, config: &[u8]) -> io::Result<Self> {
        let (mission, inputs) = take.into_recording();
        Self::prepare(mission, inputs, config)
    }

    fn prepare(mission: Mission, inputs: Vec<[Action; 4]>, config: &[u8]) -> io::Result<Self> {
        if config.len() > MAX_CONFIG {
            return Err(invalid("Ownership placement too large"));
        }
        let layout: Config = serde_json::from_slice(config)?;
        if serde_json::from_slice::<Value>(config)? != json!(layout) {
            return Err(invalid("Expected named ownership settings"));
        }
        let grid = Grid::new(&layout, &mission)?;
        let mut h = Sha256::new()
            .chain_update(b"Taktvale crossing owners v1\0")
            .chain_update(mission.identity())
            .chain_update(serde_json::to_vec(&layout)?)
            .chain_update((inputs.len() as u32).to_le_bytes());
        for row in &inputs {
            h.update(row.map(|a| a as u8));
        }
        Ok(Self {
            mission,
            inputs,
            grid,
            config: layout,
            identity: h.finalize().into(),
        })
    }

    pub fn run(&self, operation: Operation<'_>, schedule: Schedule) -> io::Result<Value> {
        self.execute_with(operation, schedule, None)
    }

    /// Save the simulation and occupied storage cells under one generation.
    pub fn partitioned(
        &self,
        operation: Operation<'_>,
        schedule: Schedule,
        metres: u8,
    ) -> io::Result<Value> {
        if matches!(operation, Operation::Run | Operation::Trace { .. }) {
            return Err(invalid("Storage requires a checkpoint operation"));
        }
        self.execute_with(
            operation,
            schedule,
            Some(store::regions::Regions::new(metres)?),
        )
    }

    fn execute_with(
        &self,
        operation: Operation<'_>,
        schedule: Schedule,
        regions: Option<store::regions::Regions>,
    ) -> io::Result<Value> {
        let mut cache = Cache::new(self.grid, schedule.workers, schedule.delivery)?;
        let mut session = Session::start(self, &mut cache)?;
        let response = session.execute(operation, schedule.host, regions)?;
        cache.finish(response)
    }
}

struct Session<'a, 'b> {
    trial: &'a Trial,
    live: Live<'a>,
    owners: Ledger,
    digest: [u8; 32],
    cache: &'b mut Cache,
}

fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        write!(&mut s, "{b:02x}").unwrap();
        s
    })
}

impl<'a, 'b> Session<'a, 'b> {
    fn start(trial: &'a Trial, cache: &'b mut Cache) -> io::Result<Self> {
        let live = Live::new(&trial.mission)?;
        let view = live.view()?;
        let owners = Ledger::new(trial.grid, &view.state)?;
        cache.admit(&view, owners.members())?;
        let digest = Sha256::new()
            .chain_update(trial.identity)
            .chain_update(serde_json::to_vec(&owners)?)
            .finalize()
            .into();
        Ok(Self {
            trial,
            live,
            owners,
            digest,
            cache,
        })
    }

    fn end(&self) -> u32 {
        self.trial.inputs.len() as u32
    }

    fn step(&mut self) -> io::Result<Turn> {
        let tick = self.live.tick();
        let turn = self.cache.step(
            &mut self.live,
            *self
                .trial
                .inputs
                .get(tick as usize)
                .ok_or_else(|| invalid("Crossing has ended"))?,
        )?;
        let view = self.live.view()?;
        let next = self
            .owners
            .propose(self.trial.grid, &turn.frame, &self.trial.mission)?;
        self.cache.admit(&view, next.members())?;
        let previous = self.digest;
        self.digest = Sha256::new()
            .chain_update(previous)
            .chain_update(turn.digest)
            .chain_update(serde_json::to_vec(&next)?)
            .finalize()
            .into();

        self.owners = next;
        Ok(turn)
    }

    fn advance(&mut self, stop: u32, trace: bool) -> io::Result<Vec<Value>> {
        if !(self.live.tick()..=self.end()).contains(&stop) {
            return Err(invalid("Invalid ownership stop"));
        }
        let mut rows = vec![];
        while self.live.tick() < stop {
            let previous = self.digest;
            let before = trace.then_some(self.owners);
            let turn = self.step()?;
            if let Some(before) = before {
                rows.push(json!({"input":turn.frame.tick,"boundary":self.live.tick(),"world_tick":self.trial.grid.tick(self.live.tick())?,
                    "previous":hex(&previous),"transaction":hex(&self.digest),
                    "moves":before.moves(&self.owners),"turn":turn.frame,"crossing_trace":hex(&turn.digest),
                    "timber":self.owners.stock()}));
            }
        }
        Ok(rows)
    }

    fn snapshot(&self) -> io::Result<Value> {
        Ok(json!({"version":FORMAT,"source":hex(&self.trial.identity),
            "config":self.trial.config,"tip":hex(&self.digest),"boundary":self.live.tick(),
            "world_tick":self.trial.grid.tick(self.live.tick())?,"end":self.end(),
            "owners":self.owners,"crossing":self.live.summary()?}))
    }
}
