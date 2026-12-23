//! Physical follow-through for the fighters and guardian. The action journal remains the sole
//! authority for hits, recovery, position and the next input.
mod binding;
mod guardian;
mod rise;
#[cfg(test)]
mod tests;
use super::{
    kinetics,
    models::{Encounter, FallenGuardian, Presentation},
};
use crate::{
    dynamics::{Drive, Environment, Frame, Simulation, Vec3},
    math::V,
    mesh::Mesh,
    rig::Draw,
    wind::{Volume, Weather},
};
use anyhow::{Context, Result, ensure};
use binding::{Binding, HEAD, MANTLE, TORSO, metric, view};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use taktvale_action::hunt::{self, Hunt};
use taktvale_compound::{EmbeddedRig, Rig};

pub const WARDEN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/warden.tvcp"));
static WARDEN_RIG: EmbeddedRig = EmbeddedRig::new(WARDEN);

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub impulse_percent: u16,
    pub wind_percent: u16,
}

impl Settings {
    pub fn check(self) -> Result<()> {
        ensure!(
            self.impulse_percent <= 200 && self.wind_percent <= 200,
            "Use physics impulse and wind percentages in 0..=200"
        );
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct Landing {
    pub at: V,
    pub age: u32,
    pub seed: u32,
    pub strength: f32,
}

struct Down {
    remaining: u32,
    home: Vec3,
    front: Vec3,
    guardian: Vec3,
    live: bool,
}
struct Actor {
    rise: Option<rise::Rise>,
    solver: Simulation,
    down_ticks: u32,
    frames: [Frame; binding::COUNT],
}

impl Actor {
    fn step(
        &mut self,
        target: &[Frame; binding::COUNT],
        world: &Environment,
        wind: &Volume,
        settings: Settings,
        hit: Option<V>,
        fallen: Option<Down>,
    ) -> Result<()> {
        let down = fallen.is_some();
        // A victory cancels the host's pending stand events. Release
        // an interrupted get-up instead of suspending the actor mid-stride.
        if fallen.as_ref().is_none_or(|cue| !cue.live) {
            self.rise = None;
        }
        let core = self.frames[TORSO];
        if down && self.down_ticks == 0 {
            let direction = hit
                .map(metric)
                .unwrap_or_else(|| core.rotation.apply(Vec3::Z));
            let impulse =
                (direction * 100. + Vec3::Y * 37.) * (f64::from(settings.impulse_percent) * 0.01);
            self.solver
                .impulse(TORSO, core.point(Vec3(0.145, 0.43, 0.)), impulse)
                .map_err(anyhow::Error::msg)?;
        }
        self.down_ticks = if down { self.down_ticks + 1 } else { 0 };
        let mut drives = if down {
            [Drive::Free; binding::COUNT]
        } else {
            target.map(Drive::Animated)
        };
        if let Some(cue) = fallen
            && cue.live
            && cue.remaining <= rise::TICKS
        {
            let recovery = self.rise.get_or_insert_with(|| {
                rise::Rise::start(self.frames, cue.home, cue.front, cue.guardian)
            });
            drives = recovery
                .solve(cue.remaining, cue.guardian, &self.frames)
                .map(Drive::Animated);
        }
        let centre = self.frames[MANTLE].point(Vec3(0., -0.54, 0.23));
        let air = metric(wind.velocity(view(centre)));
        let lift = 0.24 * air.0.hypot(air.2);
        drives[MANTLE] = Drive::Wind {
            air: (air + Vec3::Y * lift) * (f64::from(settings.wind_percent) * 0.006),
            rest: match drives[TORSO] {
                Drive::Animated(f) => Some(f.rotation),
                _ => None,
            },
        };
        self.solver
            .tick(&drives, world)
            .map_err(anyhow::Error::msg)?;
        for (frame, p) in self.frames.iter_mut().zip(self.solver.poses()) {
            *frame = p;
        }
        Ok(())
    }

    fn describe(&self, slot: usize) -> Value {
        let [body, head, coat] = [TORSO, HEAD, MANTLE].map(|i| self.frames[i]);
        json!({
            "slot":slot,"down_ticks":self.down_ticks,
            "recovery":self.rise.as_ref().map(|r|json!({"phase":r.label(),"tick":r.age,"focus_m":r.focus.array()})),
            "hips_m":body.at.array(),"head_m":head.at.array(),
            "hem_m":coat.point(binding::HEM).array(),
            "mantle_deg":(body.rotation.inverse()*coat.rotation).turn().array().map(f64::to_degrees),
            "contacts":self.solver.contact_count(),
            "max_joint_gap_mm":self.solver.joint_error()*1000.,
            "lowest_m":self.solver.lowest_point(),
        })
    }
}

pub struct Ensemble {
    binding: Binding,
    boss: &'static Rig,
    guardian: guardian::History,
    world: Environment,
    people: [Option<Actor>; 4],
    homes: [Vec3; 4],
    weather: Weather,
    style: kinetics::Style,
    settings: Settings,
    wind: Arc<Volume>,
    tick: Option<u32>,
}

impl Ensemble {
    pub fn new(settings: Settings, style: kinetics::Style, weather: Weather) -> Result<Self> {
        settings.check()?;
        Ok(Self {
            binding: Binding::new(WARDEN_RIG.get().map_err(anyhow::Error::msg)?)?,
            boss: hunt::guardian::RIG.get().map_err(anyhow::Error::msg)?,
            world: Environment::default(),
            guardian: guardian::History::default(),
            people: Default::default(),
            homes: Default::default(),
            settings,
            weather,
            style,
            wind: Arc::default(),
            tick: None,
        })
    }

    pub fn reset(&mut self) {
        self.tick = None;
        self.guardian = guardian::History::default();
        self.people = Default::default();
    }

    pub fn advance(
        &mut self,
        models: &Encounter,
        h: &Hunt,
        boundary: u32,
        motion: Presentation<'_>,
    ) -> Result<()> {
        if self.tick.is_none() {
            self.homes = h
                .state()
                .members
                .map(|m| metric(super::units(m.body.feet().world())));
        }
        let team = models.team(h, 0);
        let mut scratch = Mesh::default();
        team.wind(&mut scratch.gusts);
        if Arc::get_mut(&mut self.wind).is_none() {
            self.wind = Arc::default();
        }
        let air = Arc::get_mut(&mut self.wind).unwrap();
        air.refresh_tick(self.weather, boundary, V::default(), &scratch.gusts);
        self.guardian
            .advance(h, motion, team.effects, self.settings)?;
        if let Some(fall) = &self.guardian.fall {
            self.world.follow(&fall.sim);
        } else {
            self.world
                .place(self.boss, &h.guardian_pose(), [0; 3])
                .map_err(anyhow::Error::msg)?;
        }
        for (i, member) in h.state().members.iter().enumerate() {
            scratch.draws.clear();
            team.fighter(&mut scratch, i, self.style, motion.fighters[i], false);
            let target = self.binding.targets(&scratch.draws)?;
            let down = member.hp == 0;
            let hit = team
                .effects
                .iter()
                .rev()
                .find(|e| e.target == i as u8 && e.tick + 1 == h.state().tick)
                .map(|e| e.push);
            // A forced spawn teleports the authoritative character. The new
            // body must not inherit the old landing speed or a stretched cape.
            let reset = self.people[i].as_ref().is_none_or(|actor| {
                !down
                    && ((actor.down_ticks > 0 && actor.rise.is_none())
                        || (target[TORSO].at - actor.frames[TORSO].at).length() > 1.25)
            });
            if reset {
                self.people[i] = Some(Actor {
                    rise: None,
                    solver: self.binding.start(&target)?,
                    down_ticks: 0,
                    frames: target,
                });
            }
            self.people[i].as_mut().unwrap().step(
                &target,
                &self.world,
                air,
                self.settings,
                hit,
                down.then(|| Down {
                    remaining: member.recover_at.saturating_sub(h.state().tick),
                    home: self.homes[i],
                    front: metric(super::aim(member.aim)),
                    guardian: metric(super::units(h.state().boss.at)),
                    live: h.state().boss.hp > 0,
                }),
            )?;
        }
        self.tick = Some(boundary);
        Ok(())
    }

    pub fn tracking(&self, seat: usize, origin: V) -> V {
        if let Some(person) = self.people.get(seat).and_then(Option::as_ref)
            && let Some(r) = &person.rise
        {
            return origin.blend(view(r.focus), r.phase() as f32);
        }
        origin
    }

    pub fn impacts(&self) -> impl Iterator<Item = Landing> + '_ {
        self.guardian
            .fall
            .iter()
            .flat_map(|f| f.ground.into_iter().flatten())
    }

    pub fn fallen_points(&self) -> Option<[V; 3]> {
        self.guardian.fall.as_ref().map(|pose| pose.sight_points())
    }

    pub fn fallen(&self) -> Option<&dyn FallenGuardian> {
        self.guardian
            .fall
            .as_ref()
            .map(|pose| pose as &dyn FallenGuardian)
    }

    pub fn wind(&self, boundary: u32) -> Option<Arc<Volume>> {
        (self.tick == Some(boundary)).then(|| self.wind.clone())
    }

    pub fn dress(&self, draws: &mut [Draw]) -> Result<()> {
        let mut rest = draws;
        for person in &self.people {
            let Some(actor) = person else { continue };
            let start = rest
                .iter()
                .position(|d| d.name() == "tunic")
                .context("Missing Warden tunic")?;
            let parts = &mut rest[start..];
            let n = parts
                .iter()
                .skip(1)
                .position(|d| d.name() == "tunic")
                .map_or(parts.len(), |i| i + 1);
            let (current, next) = parts.split_at_mut(n);
            binding::dress(
                current,
                &actor.frames,
                actor.down_ticks > 0,
                actor.rise.as_ref(),
            );
            rest = next;
        }
        Ok(())
    }

    pub fn report(&self) -> Value {
        let actors = self
            .people
            .iter()
            .enumerate()
            .filter_map(|(slot, p)| p.as_ref().map(|p| p.describe(slot)))
            .collect::<Vec<_>>();
        json!({"tick":self.tick,"bodies_per_actor":binding::COUNT,"actors":actors,
            "guardian": self.guardian.fall.as_ref().map(guardian::Fall::describe)})
    }
}
