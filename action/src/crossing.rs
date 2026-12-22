//! Four recorded seats share an integer collision and navigation revision.
mod audit;
pub mod compose;
mod hauling;
pub use hauling::{CARRY_LIMIT, Freight, Hauling};
mod plan;
mod replay;
pub mod schema;
pub mod survey;
mod survival;
pub use survival::{Fire, MAX_RADIUS, Survival};
pub mod lobby;
pub mod ownership;
#[cfg(test)]
mod tests;
pub mod transport;

use crate::{
    navigation::{self, Edit, Nav, Request, RequestId, Search, SearchStatus, Stamp},
    party::invalid,
    space3::{self, Axis, Body, Contact, METRE, Point, Solid, Space},
};
pub use plan::{
    Action, CEDAR, FROSTBANK, HEARTH, MAX_BYTES, MAX_ORDERS, MAX_PAIR_BYTES, MAX_TICKS, Mission,
    SAMPLE,
};
pub use replay::{
    MAX_TRANSFER, Record, Store, Turn, compare, resume,
    take::{
        CrossingView, Host, Live, MAX_EDIT_BYTES, MAX_EXTENSION, MAX_TAKE_BYTES, Overrides, Take,
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io;

const VERSION: u16 = 1;
const REACH: i64 = 2 * METRE;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supplies {
    pub felled_by: Option<u8>,
    pub built_by: Option<u8>,
    pub timber: u16,
    pub revision: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum Outcome {
    Travel {
        contact: Option<Contact>,
    },
    Boundary,
    TooFar,
    Claimed,
    MissingTimber,
    NoLog,
    EmptyLog,
    PickedUp {
        count: u16,
        at_log: u16,
    },
    Deposited {
        count: u16,
        timber: u16,
    },
    Occupied,
    NeedsShelter,
    AlreadyLit,
    Tended {
        timber: u16,
        burn_until: u32,
    },
    Committed {
        replaced: Option<u32>,
        solid: u32,
        timber: u16,
        revision: u64,
        rebuilt: Vec<navigation::TileId>,
        invalidated: RequestId,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Intent {
    pub seat: u8,
    pub action: Action,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "decision")]
pub enum Decision {
    Searching,
    Planned { steps: u32, waypoints: Vec<Point> },
    Moving,
    Arrived,
    Unreachable,
    Limited { reason: navigation::Failure },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub tick: u32,
    pub terrain: Stamp,
    pub supplies: Supplies,
    pub players: [Point; 4],
    pub creature: Point,
    pub request: RequestId,
    pub expanded: u32,
    pub waypoint: u32,
    pub pending: Option<navigation::Checkpoint>,
    pub arrived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fire: Option<Fire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hauling: Option<Freight>,
}

impl State {
    fn unmet_goals(&self) -> impl Iterator<Item = &'static str> {
        [
            ("fell", self.supplies.felled_by.is_some()),
            ("build", self.supplies.built_by.is_some()),
            ("arrival", self.arrived),
            ("tend", self.fire.is_none_or(|f| f.tended_by.is_some())),
            (
                "warmth",
                self.fire
                    .is_none_or(|f| f.exposed_at.iter().all(Option::is_none)),
            ),
        ]
        .into_iter()
        .filter_map(|(name, met)| (!met).then_some(name))
    }

    pub fn goals_met(&self) -> bool {
        self.unmet_goals().next().is_none()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Frame {
    pub tick: u32,
    pub commands: Vec<Intent>,
    pub ai: Decision,
    pub after: State,
}

struct Route {
    id: RequestId,
    search: Search,
    next: usize,
}

impl Route {
    fn new(
        plan: &plan::Plan,
        nav: &Nav,
        start: Point,
        tick: u32,
    ) -> Result<Self, navigation::StartError> {
        let stamp = nav.stamp();
        let id = RequestId {
            entity: 5,
            generation: 1,
            sequence: stamp.scope.revision + 1,
        };
        let request = Request {
            id,
            stamp,
            start,
            goal: plan.goal,
            eligible_tick: u64::from(tick),
            budget: plan.budget,
        };
        Ok(Self {
            id,
            search: nav.begin(request)?,
            next: 0,
        })
    }

    fn steer(
        &mut self,
        nav: &Nav,
        space: &Space,
        body: &mut Body,
        tick: u32,
        batch: Option<navigation::jobs::Batch<'_>>,
    ) -> io::Result<Decision> {
        let searching = self.search.next_tick().is_some();
        let status = if let Some(batch) = batch {
            batch.apply(nav, std::slice::from_mut(&mut self.search))?;
            self.search.status()
        } else {
            self.search
                .advance(nav, u64::from(tick))
                .map_err(|_| invalid("Unexpected crossing search tick"))?
        };
        let path = match status {
            SearchStatus::Pending => return Ok(Decision::Searching),
            SearchStatus::Unreachable => return Ok(Decision::Unreachable),
            SearchStatus::Limited(reason) => return Ok(Decision::Limited { reason: *reason }),
            SearchStatus::Invalidated { .. } => return Err(invalid("Stale crossing search")),
            SearchStatus::Found(path) => path,
        };
        if path.request != self.id || !nav.is_current(path.stamp) {
            return Err(invalid("Stale crossing path"));
        }
        if searching {
            self.next = 1;
            return Ok(Decision::Planned {
                steps: path.steps,
                waypoints: path.waypoints.clone(),
            });
        }
        let Some(&goal) = path.waypoints.get(self.next) else {
            return Ok(Decision::Arrived);
        };
        let [x, y, z] = body.feet().world();
        let (axis, distance) = match (goal[0] - x, goal[1] - y, goal[2] - z) {
            (d, 0, 0) if d != 0 => (Axis::X, d),
            (0, 0, d) if d != 0 => (Axis::Z, d),
            _ => return Err(invalid("Unexpected crossing waypoint")),
        };
        let limit = space3::MAX_GROUNDED_TRAVEL;
        let (moved, hits) = space
            .advance_grounded(*body, axis, distance.clamp(-limit, limit))
            .map_err(|_| invalid("Path lost ground support"))?;
        if !hits.is_empty() {
            return Err(invalid("Path and collision geometry disagree"));
        }
        *body = moved;
        if moved.feet().world() == goal {
            self.next += 1;
        }
        Ok(if self.next == path.waypoints.len() {
            Decision::Arrived
        } else {
            Decision::Moving
        })
    }
}

struct Game<'a> {
    mission: &'a Mission,
    tick: u32,
    nav: Nav,
    space: Space,
    supplies: Supplies,
    fire: Option<Fire>,
    hauling: Option<Freight>,
    players: [Body; 4],
    creature: Body,
    route: Route,
}

fn close(point: Point, bounds: Solid) -> bool {
    let mut remaining = REACH * REACH;
    for i in [0, 2] {
        let d = point[i] - point[i].clamp(bounds.min[i], bounds.max[i]);
        if d.abs() > REACH {
            return false;
        }
        remaining -= d * d;
    }
    remaining >= 0
}

fn collision(nav: &Nav) -> io::Result<Space> {
    Space::new(nav.solids().collect()).map_err(|_| invalid("Invalid crossing collision geometry"))
}

impl<'a> Game<'a> {
    fn new(mission: &'a Mission) -> io::Result<Self> {
        let plan = &mission.plan;
        let nav = mission.initial()?;
        let space = collision(&nav)?;
        let spawn = |point| {
            let body = space
                .spawn(point)
                .map_err(|_| invalid("Invalid crossing spawn"))?;
            if !mission.contains(point) || body.support() != Some(mission.floor.id) {
                return Err(invalid("Unsupported crossing spawn"));
            }
            Ok(body)
        };
        let [a, b, c, d] = plan.players;
        let players = [spawn(a)?, spawn(b)?, spawn(c)?, spawn(d)?];
        let creature = spawn(plan.start)?;
        let route = Route::new(plan, &nav, plan.start, 0)
            .map_err(|_| invalid("Invalid crossing request"))?;
        Ok(Self {
            mission,
            tick: 0,
            nav,
            space,
            supplies: Supplies::default(),
            fire: plan.survival.map(Fire::new),
            hauling: plan.hauling.map(|_| Freight::default()),
            players,
            creature,
            route,
        })
    }

    fn state(&self) -> State {
        let creature = self.creature.feet().world();
        State {
            tick: self.tick,
            terrain: self.nav.stamp(),
            supplies: self.supplies,
            fire: self.fire,
            hauling: self.hauling,
            players: self.players.map(|b| b.feet().world()),
            creature,
            request: self.route.id,
            expanded: self.route.search.expanded(),
            waypoint: self.route.next as u32,
            pending: self.route.search.checkpoint(),
            arrived: creature == self.mission.plan.goal,
        }
    }

    fn project_move(&self, from: Body, action: Action) -> io::Result<(Body, Outcome)> {
        let (axis, sign) = match action {
            Action::West => (Axis::X, -1),
            Action::East => (Axis::X, 1),
            Action::North => (Axis::Z, -1),
            Action::South => (Axis::Z, 1),
            _ => return Err(invalid("Expected a crossing movement")),
        };
        let step = space3::MAX_GROUNDED_TRAVEL * sign;
        let (body, hits) = match self.space.advance_grounded(from, axis, step) {
            Ok(row) => row,
            Err(
                space3::GroundedError::UnsupportedEnd
                | space3::GroundedError::Geometry(space3::Error::RegionOverflow),
            ) => return Ok((from, Outcome::Boundary)),
            Err(_) => return Err(invalid("Invalid crossing motion")),
        };
        if !self.mission.contains(body.feet().world()) {
            return Ok((from, Outcome::Boundary));
        }
        Ok((
            body,
            Outcome::Travel {
                contact: hits.first().copied(),
            },
        ))
    }

    fn claim(&mut self, index: usize, fell: bool) -> io::Result<Outcome> {
        let p = &self.mission.plan;
        let mut supplies = self.supplies;
        let seat = index as u8 + 1;
        let (target, created) = if fell {
            if supplies.felled_by.is_some() {
                return Ok(Outcome::Claimed);
            }
            supplies.felled_by = Some(seat);
            if self.hauling.is_none() {
                supplies.timber = p.timber;
            }
            (p.tree, p.log)
        } else {
            if supplies.built_by.is_some() {
                return Ok(Outcome::Claimed);
            }
            let Some(rest) = supplies.timber.checked_sub(p.cost) else {
                return Ok(Outcome::MissingTimber);
            };
            supplies.timber = rest;
            supplies.built_by = Some(seat);
            (p.shelter, p.shelter)
        };
        if !close(self.players[index].feet().world(), target) {
            return Ok(Outcome::TooFar);
        }
        supplies.revision += 1;
        let mut nav = self.nav.clone();
        let mut edits = vec![Edit::Upsert(created)];
        if fell {
            edits.push(Edit::Remove(p.tree.id));
        }
        let update = nav
            .commit(&edits)
            .map_err(|_| invalid("Crossing edit failed"))?;
        let space = collision(&nav)?;
        let mut players = self.players;
        let mut creature = self.creature;
        for body in players.iter_mut().chain(std::iter::once(&mut creature)) {
            let Ok(pose) = space.spawn(body.feet().world()) else {
                return Ok(Outcome::Occupied);
            };
            if pose.support() != Some(self.mission.floor.id) {
                return Ok(Outcome::Occupied);
            }
            *body = pose;
        }
        let route = match Route::new(p, &nav, creature.feet().world(), self.tick) {
            Ok(route) => route,
            Err(navigation::StartError::InvalidEndpoint { .. }) => return Ok(Outcome::Occupied),
            Err(_) => return Err(invalid("Cannot schedule crossing reroute")),
        };
        let invalidated = self.route.id;
        if !matches!(
            self.route.search.advance(&nav, u64::from(self.tick)),
            Ok(SearchStatus::Invalidated { .. })
        ) {
            return Err(invalid("Route survived a geometry change"));
        }
        self.nav = nav;
        self.space = space;
        self.players = players;
        self.creature = creature;
        self.route = route;
        self.supplies = supplies;
        if fell && let Some(stock) = &mut self.hauling {
            stock.at_log = p.timber;
        }
        Ok(Outcome::Committed {
            replaced: fell.then_some(p.tree.id),
            solid: created.id,
            timber: supplies.timber,
            revision: update.stamp.scope.revision,
            rebuilt: update.rebuilt,
            invalidated,
        })
    }

    fn step(&mut self, inputs: [Action; 4]) -> io::Result<Frame> {
        self.step_with(inputs, None)
    }

    fn step_with(
        &mut self,
        inputs: [Action; 4],
        schedule: Option<navigation::jobs::Schedule<'_>>,
    ) -> io::Result<Frame> {
        let tick = self.tick;
        if tick >= self.mission.ticks() {
            return Err(invalid("Crossing has ended"));
        }
        self.mission.validate_inputs(inputs)?;
        let batch = schedule
            .map(|jobs| {
                jobs.prepare(
                    &self.nav,
                    u64::from(tick),
                    std::slice::from_ref(&self.route.search),
                )
            })
            .transpose()?;
        let mut commands = Vec::new();
        for (index, action) in inputs.into_iter().enumerate() {
            let outcome = match action {
                Action::Wait => continue,
                Action::West | Action::East | Action::North | Action::South => {
                    let (body, outcome) = self.project_move(self.players[index], action)?;
                    self.players[index] = body;
                    outcome
                }
                Action::Fell => self.claim(index, true)?,
                Action::Build => self.claim(index, false)?,
                Action::Haul => self
                    .hauling
                    .as_mut()
                    .ok_or_else(|| invalid("Missing timber stock"))?
                    .haul(
                        self.mission
                            .plan
                            .hauling
                            .ok_or_else(|| invalid("Missing hauling rules"))?,
                        self.mission.plan.log,
                        &mut self.supplies,
                        index,
                        self.players[index].feet().world(),
                    ),
                Action::Tend => self
                    .fire
                    .as_mut()
                    .ok_or_else(|| invalid("Missing crossing fire"))?
                    .tend(
                        self.mission
                            .plan
                            .survival
                            .ok_or_else(|| invalid("Missing survival rules"))?,
                        &mut self.supplies,
                        tick,
                        index as u8 + 1,
                        self.players[index].feet().world(),
                    ),
            };
            commands.push(Intent {
                seat: index as u8 + 1,
                action,
                outcome,
            });
        }
        if let (Some(fire), Some(rule)) = (&mut self.fire, self.mission.plan.survival) {
            fire.pulse(rule, tick, &self.players);
        }
        let ai = self
            .route
            .steer(&self.nav, &self.space, &mut self.creature, tick, batch)?;
        self.tick += 1;
        Ok(Frame {
            tick,
            commands,
            ai,
            after: self.state(),
        })
    }
}
