use super::{
    Coord, Counts, Leg, MAX_INPUT, MAX_LEGS, MAX_STEPS, MAX_WORK, Path, Plan, Result, SIDE, World,
    feed,
};

/// A single live traveler. Only a finalized route has a replay identity.
pub struct Hike {
    simulation: World,
    route: Plan,
}

impl Hike {
    pub fn new(source: &Plan, slot: u8) -> Result<Self> {
        source.check()?;
        let start = source
            .paths
            .iter()
            .find(|p| p.slot == slot)
            .ok_or("unknown_slot")?
            .start;
        let ticks = MAX_STEPS.min((MAX_WORK / (9 * u64::from(source.herd))) as u32);
        let mut route = Plan {
            version: source.version,
            seed: source.seed,
            radius: source.radius,
            herd: source.herd,
            ticks,
            paths: vec![Path {
                slot: 0,
                start,
                legs: vec![Leg {
                    ticks,
                    step: [0, 0],
                }],
            }],
        };
        let simulation = World::new(route.clone())?;
        route.ticks = 0;
        route.paths[0].legs.clear();
        Ok(Self { simulation, route })
    }

    pub fn tick(&self) -> u32 {
        self.route.ticks
    }
    pub fn position(&self) -> Coord {
        self.simulation.players[0].at
    }
    pub fn counts(&self) -> &Counts {
        self.simulation.counts()
    }
    pub fn duration(&self) -> u32 {
        self.simulation.limit
    }
    pub fn actors(&self) -> Vec<feed::Actor> {
        feed::View::sample(&self.simulation, 0)
            .expect("active trail")
            .into_actors()
    }
    pub fn step(&mut self, mut input: [i16; 2]) -> Result<()> {
        if self.tick() == self.duration() {
            return Err("end_of_route");
        }
        if input.iter().any(|d| d.unsigned_abs() > 512) {
            return Err("invalid_leg");
        }
        let min = -self.route.radius * SIDE;
        let max = (self.route.radius + 1) * SIDE - 1;
        for (d, x) in input.iter_mut().zip(self.position()) {
            *d = ((x + i32::from(*d)).clamp(min, max) - x) as i16;
        }
        let legs = &mut self.route.paths[0].legs;
        if let Some(last) = legs.last_mut()
            && last.step == input
        {
            last.ticks += 1;
        } else {
            if legs.len() >= MAX_LEGS {
                return Err("leg_limit");
            }
            legs.push(Leg {
                ticks: 1,
                step: input,
            });
        }
        // The provisional path has a single leg spanning the entire live session.
        self.simulation.players[0].path.legs[0].step = input;
        self.simulation.advance()?;
        self.route.ticks += 1;
        Ok(())
    }

    /// Rebuild from the recorded inputs before exposing a portable replay.
    pub fn finish(&self) -> Result<(&Plan, World)> {
        if self.tick() == 0 {
            return Err("empty_route");
        }
        self.route.budget(self.tick())?;
        if serde_json::to_vec(&self.route).unwrap().len() > MAX_INPUT {
            return Err("input_limit");
        }
        let mut replay = World::new(self.route.clone())?;
        replay.advance_to(self.tick())?;
        let a = &self.simulation;
        if replay.counts() != a.counts()
            || replay.position(0) != a.position(0)
            || replay.avatar(0) != a.avatar(0)
            || replay.active_len() != a.active_len()
            || replay.sleeping != a.sleeping
            || a.active_keys().any(|k| replay.animals(k) != a.animals(k))
        {
            return Err("replay_diverged");
        }
        Ok((&self.route, replay))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wilds::{RADIUS, SAMPLE};
    #[test]
    fn every_control_can_be_replayed_including_clamped_steps_and_wakes() {
        let mut p = Plan::read(SAMPLE.as_bytes()).unwrap();
        p.paths.truncate(1);
        p.paths[0].start = [-RADIUS * SIDE, 0];
        p.radius = RADIUS;
        let mut h = Hike::new(&p, 0).unwrap();
        assert!(matches!(h.finish(), Err("empty_route")));
        assert_eq!(h.step([i16::MIN, 0]), Err("invalid_leg"));
        for v in [[-512, 0], [512, 0], [512, 0], [-512, 0], [-512, 0]] {
            for _ in 0..512 {
                h.step(v).unwrap();
            }
        }
        assert_eq!(h.tick(), 2560);
        assert_eq!(h.position(), p.paths[0].start);
        assert!(h.counts().wakes > 0);
        let (q, w) = h.finish().unwrap();
        assert_eq!(q.paths[0].legs.len(), 3);
        assert_eq!(q.paths[0].legs[0].step, [0, 0]);
        assert_eq!(h.actors(), feed::View::sample(&w, 0).unwrap().actors());
        assert_eq!(*q, Plan::read(&serde_json::to_vec(q).unwrap()).unwrap());
    }
    #[test]
    fn refusing_an_extra_leg_leaves_a_loadable_route() {
        let p = Plan::read(SAMPLE.as_bytes()).unwrap();
        let mut h = Hike::new(&p, 1).unwrap();
        for i in 0..MAX_LEGS {
            h.step([if i % 2 == 0 { 512 } else { -512 }, -512]).unwrap();
        }
        let state = h.actors();
        assert_eq!(h.step([0, 0]), Err("leg_limit"));
        assert_eq!(state, h.actors());
        assert_eq!(h.finish().unwrap().0.paths[0].legs.len(), MAX_LEGS);
    }
}
