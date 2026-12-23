//! The same accepted turns drive the camera, motion, commands and exported take.
use crate::{performance::Picture, vector::V};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use taktvale_action::{
    crossing::{Action, CrossingView, Decision, Host, Live, Mission, Outcome, State, Take, Turn},
    space3::{METRE, Point, Solid},
};

pub enum Source {
    Plan(Box<Mission>),
    Recording(Box<Take>),
}

impl Source {
    pub fn mission(&self) -> &Mission {
        match self {
            Self::Plan(m) => m,
            Self::Recording(t) => t.mission(),
        }
    }
    pub fn limit(&self) -> u32 {
        match self {
            Self::Plan(m) => m.ticks(),
            Self::Recording(t) => t.ticks(),
        }
    }
}

pub fn centre(s: Solid) -> Point {
    std::array::from_fn(|i| s.min[i] + (s.max[i] - s.min[i]) / 2)
}
pub fn metres(p: Point, origin: Point) -> V {
    let [x, y, z] = std::array::from_fn(|i| (p[i] - origin[i]) as f32 / METRE as f32);
    V(x, y, z)
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Motion {
    pub yaw: f32,
    pub distance: f32,
    pub drive: f32,
    pub turning: f32,
    pub pickup: Option<u32>,
    pub unload: Option<u32>,
    pub arrival: Option<u32>,
    last_move: u32,
    last_action: u32,
    pub last_swing: Option<(u32, bool)>,
    pub aim: f32,
}

impl Motion {
    fn face(&mut self, delta: V) {
        if delta.0 != 0. || delta.2 != 0. {
            self.yaw = delta.0.atan2(delta.2);
        }
    }
    fn step(&mut self, from: Point, to: Point, tick: u32) {
        self.drive = if from == to {
            (self.drive - 0.36).max(0.)
        } else {
            (self.drive + 0.65).min(1.)
        };
        if from != to {
            let delta = metres(to, from);
            self.face(delta);
            self.distance += delta.length();
            self.last_move = tick;
        }
    }
    pub fn idle_turns(&self, tick: u32) -> u32 {
        let last = self.last_move.max(self.last_action);
        if last == 0 {
            u32::MAX
        } else {
            tick.saturating_sub(last)
        }
    }
    pub fn settle(&mut self, old: Self) {
        let delta = self.yaw - old.yaw;
        self.turning = old.turning * 0.43 + delta.sin().atan2(delta.cos()).clamp(-1.4, 1.4) * 0.57;
    }
    pub fn work(&self, tick: u32) -> (f32, bool) {
        match self.last_swing {
            Some((at, is_build)) if tick - at < 12 => ((tick - at + 1) as f32 / 12., is_build),
            _ => (0., false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub tick: u32,
    pub worker: usize,
    pub from: V,
    pub mark: V,
}

pub struct Session<'a> {
    source: &'a Source,
    live: Live<'a>,
    start: u32,
    pub end: u32,
    pub world: CrossingView,
    pub trail_start: Point,
    pub workers: [Motion; 4],
    pub animal: Motion,
    previous: Option<Picture>,
    pub cut: Option<Cut>,
    pub build: Option<(u32, V)>,
    pub light: Option<u32>,
    pub route: Vec<Point>,
    pub last: Option<Turn>,
    notices: [Option<(u32, &'static str)>; 4],
}

impl<'a> Session<'a> {
    pub fn open(source: &'a Source, start: u32, extend: bool, host: Host) -> Result<Self> {
        ensure!(start <= source.limit(), "Boundary is beyond the source");
        let live = Live::new(source.mission())?;
        let world = live.view()?;
        let mut workers = [Motion::default(); 4];
        for (i, m) in workers.iter_mut().enumerate() {
            let target = if i < 2 { world.tree } else { world.shelter };
            m.face(metres(centre(target), world.state.players[i]));
        }
        let mut animal = Motion::default();
        animal.face(metres(world.goal, world.state.creature));
        let mut game = Self {
            source,
            start,
            trail_start: world.state.creature,
            world,
            workers,
            animal,
            previous: None,
            cut: None,
            build: None,
            light: None,
            route: Vec::new(),
            last: None,
            notices: [None; 4],
            end: if extend { live.end() } else { source.limit() },
            live,
        };
        // Rebuild presentation history as well as the authoritative prefix.
        while game.tick() < start {
            game.step(None)?;
        }
        if let Source::Recording(take) = source
            && start == take.ticks()
        {
            game.live = take.resume()?;
        }
        if start < game.end {
            game.live.connect(host)?;
        }
        Ok(game)
    }

    pub fn tick(&self) -> u32 {
        self.world.state.tick
    }
    pub fn picture(&self, blend: f32) -> Picture {
        let now = Picture::new(self);
        match self.previous {
            Some(prior) if blend < 1. => prior.between(now, blend),
            _ => now,
        }
    }

    pub fn done(&self) -> bool {
        self.tick() == self.end
    }

    pub fn mission_complete(&self) -> bool {
        self.tick() == self.live.end()
    }

    pub fn step(&mut self, manual: Option<(u8, Action)>) -> Result<()> {
        ensure!(!self.done(), "Recording ended");
        let recorded = match self.source {
            Source::Recording(take) => take.inputs().get(self.tick() as usize).copied(),
            _ => None,
        };
        let mut commands = match recorded {
            Some(actions) => actions,
            None => self.live.guided()?,
        };
        if let Some((seat, action)) = manual {
            ensure!((1..=4).contains(&seat), "Choose seat 1 to 4");
            commands[usize::from(seat - 1)] = action;
        }
        self.apply(commands)
    }

    pub fn apply(&mut self, commands: [Action; 4]) -> Result<()> {
        ensure!(!self.done(), "Recording ended");
        let turn = self.live.step(commands)?;
        let after = self.live.view()?;
        let prior = Picture::new(self);
        self.animate(&turn, &after.state);
        self.animal.settle(prior.animal);
        for (worker, before) in self.workers.iter_mut().zip(prior.workers) {
            worker.settle(before);
        }
        self.previous = Some(prior);
        self.world = after;
        self.last = Some(turn);
        Ok(())
    }

    pub fn notice(&self, seat: u8) -> Option<&'static str> {
        let (tick, label) = self.notices[usize::from(seat - 1)]?;
        (self.tick() - tick < 24).then_some(label)
    }

    fn animate(&mut self, turn: &Turn, after: &State) {
        let before = &self.world.state;
        if after.arrived && !before.arrived {
            self.animal.arrival = Some(after.tick);
        }
        if before.terrain != after.terrain {
            self.route.clear();
        }
        if let Decision::Planned { waypoints, .. } = &turn.frame.ai {
            self.route.clone_from(waypoints);
        }
        self.animal
            .step(before.creature, after.creature, after.tick);
        for (i, worker) in self.workers.iter_mut().enumerate() {
            worker.step(before.players[i], after.players[i], after.tick);
        }
        for command in &turn.frame.commands {
            let i = usize::from(command.seat - 1);
            let label = match &command.outcome {
                Outcome::Boundary => Some("EDGE OF CAMP"),
                Outcome::TooFar => Some("MOVE CLOSER"),
                Outcome::Claimed => Some("ALREADY DONE"),
                Outcome::MissingTimber => Some("NEED TIMBER"),
                Outcome::NoLog => Some("FELL THE TREE FIRST"),
                Outcome::EmptyLog => Some("NO WOOD AT THE LOG"),
                Outcome::PickedUp { .. } => Some("CARRY TO THE DEPOT"),
                Outcome::Deposited { .. } => Some("WOOD DELIVERED"),
                Outcome::AlreadyLit => Some("FIRE ALREADY LIT"),
                Outcome::NeedsShelter => Some("BUILD SHELTER FIRST"),
                Outcome::Tended { .. } => Some("FIRE LIT"),
                Outcome::Occupied => Some("SPACE BLOCKED"),
                Outcome::Committed { .. } => Some(if command.action == Action::Fell {
                    if after.hauling.is_some() {
                        "WOOD AT THE LOG"
                    } else {
                        "TIMBER STORED"
                    }
                } else {
                    "SHELTER BUILT"
                }),
                Outcome::Travel { contact: Some(_) } => Some("PATH BLOCKED"),
                Outcome::Travel { contact: None } => None,
            };
            if let Some(label) = label {
                self.notices[i] = Some((after.tick, label));
            }
            if matches!(
                command.outcome,
                Outcome::Tended { .. } | Outcome::PickedUp { .. } | Outcome::Deposited { .. }
            ) {
                self.workers[i].last_action = after.tick;
            }
            if matches!(command.outcome, Outcome::Tended { .. })
                && let Some(rule) = self.world.survival
            {
                self.light = Some(after.tick);
                self.workers[i].face(metres(rule.hearth, after.players[i]));
            }
            if matches!(command.outcome, Outcome::PickedUp { .. }) {
                self.workers[i].pickup = Some(after.tick);
                self.workers[i].face(metres(centre(self.world.log), after.players[i]));
            } else if matches!(command.outcome, Outcome::Deposited { .. })
                && let Some(rule) = self.world.hauling
            {
                self.workers[i].unload = Some(after.tick);
                self.workers[i].face(metres(rule.depot, after.players[i]));
            }
            if !matches!(command.action, Action::Fell | Action::Build)
                || matches!(command.outcome, Outcome::TooFar)
            {
                continue;
            }
            let build = command.action == Action::Build;
            let target = if build {
                self.world.shelter
            } else {
                self.world.tree
            };
            let heading = metres(centre(target), after.players[i]);
            self.workers[i].face(heading);
            self.workers[i].aim = self.workers[i].yaw;
            if matches!(command.outcome, Outcome::Committed { .. }) {
                let p = metres(after.players[i], crate::scene::origin(self));
                if build {
                    self.build = Some((after.tick, p));
                } else {
                    let towards = V(heading.0, 0., heading.2);
                    let size = metres(target.max, target.min);
                    let radius = size.0.min(size.2).min(0.42) * 0.53;
                    let lunge = (towards.length() - radius - 0.445).clamp(-0.05, 0.21);
                    self.cut = Some(Cut {
                        tick: after.tick,
                        worker: i,
                        from: p,
                        mark: p + towards.unit() * lunge,
                    });
                }
            }
            self.workers[i].last_swing = Some((after.tick, build));
            self.workers[i].last_action = after.tick + 11;
        }
    }

    pub fn take(&self) -> Result<Value> {
        Ok(self.live.capture()?)
    }
    pub fn report(&self) -> Result<Value> {
        Ok(
            json!({"start":self.start,"end":self.end,"tick":self.tick(),"replay":self.live.summary()?,
            "last_turn":self.last,"route":self.route,"traffic":self.live.traffic()}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::crossing::{Record, SAMPLE};

    #[test]
    fn all_boundaries_match_authority_and_accepted_turns() -> Result<()> {
        let src = Source::Plan(Box::new(Mission::read(SAMPLE.as_bytes())?));
        let mut guide = Record::new(src.mission())?;
        let mut play = Session::open(&src, 0, false, Host::Offline)?;
        assert!(play.step(Some((5, Action::Fell))).is_err());
        while !play.done() {
            play.step(None)?;
            assert_eq!(play.last, Some(guide.advance()?));
            assert_eq!(play.world.state, guide.state());
        }
        assert!(play.step(None).is_err());
        assert_eq!(
            play.report()?["replay"]["trace_sha256"],
            guide.summary()["trace_sha256"]
        );
        let mut manual = Session::open(&src, 7, false, Host::Player)?;
        manual.step(Some((1, Action::Wait)))?;
        assert_eq!(manual.world.state.supplies.felled_by, Some(2));
        while manual.tick() < 12 {
            manual.step(None)?;
        }
        let clip = Source::Recording(Box::new(Take::read(&serde_json::to_vec(&manual.take()?)?)?));
        let mut recorded = Session::open(&clip, 0, false, Host::Dedicated)?;
        while !recorded.done() {
            recorded.step(None)?;
        }
        assert_eq!(manual.take()?, recorded.take()?);
        assert_eq!(recorded.report()?["traffic"]["guest_checks"], 48);
        let mut resumed = Session::open(&clip, 12, true, Host::Dedicated)?;
        assert!(Session::open(&clip, 13, true, Host::Offline).is_err());
        assert_eq!(manual.picture(0.5), resumed.picture(0.5));
        while !resumed.done() {
            resumed.step(None)?;
            manual.step(None)?;
        }
        assert_eq!(resumed.take()?, manual.take()?);
        assert_eq!(resumed.report()?["replay"]["success"], true);
        Ok(())
    }
}
