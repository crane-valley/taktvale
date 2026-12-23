//! Secondary animation advances on accepted combat inputs, even when no frame is drawn.
mod dust;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{
    hunt::{ADVERSARY, Check, Decision, Hunt, Member, PLAYERS, State},
    space3::METRE,
};
use taktvale_bellback::{
    battle::{
        models::{MAX_HITSTOP, Response},
        physics::Landing,
    },
    math::{Lens, V, Y, metres},
    mesh::Mesh,
    wind::Volume,
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub hitstop_ticks: u8,
    pub mantle_percent: u8,
    pub plume_percent: u8,
    pub dust_percent: u8,
}

impl Style {
    pub fn check(self) -> Result<()> {
        ensure!(
            self.hitstop_ticks <= MAX_HITSTOP,
            "Use at most {MAX_HITSTOP} hitstop ticks"
        );
        ensure!(
            [self.mantle_percent, self.plume_percent, self.dust_percent]
                .into_iter()
                .all(|p| p <= 100),
            "Impact percentages must be in 0..=100"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
struct Stop {
    age: u8,
    span: u8,
    heavy: bool,
}

impl Stop {
    fn contact(h: &Hunt, check: &Check) -> Self {
        let hit = check.candidate;
        let Some(swing) = h.state().members[hit.attacker as usize].swing else {
            return Self::default();
        };
        let weapon = h.weapon(swing.heavy);
        let rest = &weapon.path[usize::from(hit.sample)..];
        // Rejoin by the next damage window. A late contact can use the recovery
        // only if there is no other window in this swing.
        let span = rest
            .iter()
            .position(|s| s[0] != i64::from(hit.window))
            .unwrap_or(rest.len() + usize::from(weapon.recovery));
        Self {
            age: 0,
            span: span.min(usize::from(MAX_HITSTOP) * 3) as u8,
            heavy: swing.heavy,
        }
    }

    fn lag(self, setting: u8) -> u8 {
        let hold = if self.heavy {
            setting
        } else {
            setting.div_ceil(2)
        }
        .min(self.span / 2);
        let end = self.span.min(hold * 3);
        if self.age >= end {
            0
        } else if self.age <= hold {
            self.age
        } else {
            hold - (self.age - hold) * hold / (end - hold)
        }
    }
}

#[derive(Default)]
struct Spring {
    offset: V,
    speed: V,
}

fn limit(v: V, length: f32) -> V {
    v * (length / v.length().max(length))
}

impl Spring {
    fn step(&mut self, impulse: V, stiffness: f32, damping: f32, maximum: f32) {
        self.speed = (self.speed - self.offset * stiffness) * damping + impulse;
        self.offset = limit(self.offset + self.speed, maximum);
    }
}

#[derive(Default)]
struct Actor {
    stop: Stop,
    velocity: V,
    cape: Spring,
    feather: Spring,
    landing: Option<Landing>,
}

fn forward(member: &Member) -> V {
    let [x, z] = member.aim;
    V(x as f32, 0., z as f32).unit()
}

impl Actor {
    fn step(&mut self, slot: usize, before: &Member, hunt: &Hunt, checks: &[Check]) {
        let member = &hunt.state().members[slot];
        let tick = hunt.state().tick.saturating_sub(1);
        let feet = metres(member.body.feet().world(), [0; 3]);
        let step = feet - metres(before.body.feet().world(), [0; 3]);
        if !member.online
            || !before.online
            || member.generation != before.generation
            || step.length() > 0.75
            || (before.hp == 0 && member.hp > 0)
        {
            *self = Self::default();
            return;
        }

        if member.swing.map(|s| s.start) != before.swing.map(|s| s.start) || member.swing.is_none()
        {
            self.stop = Stop::default();
        } else {
            self.stop.age = self.stop.age.saturating_add(1);
        }
        let front = forward(member);
        let mut kick = V::default();
        for check in checks.iter().filter(|c| c.result == Decision::Hit) {
            let hit = check.candidate;
            if hit.attacker as usize == slot && hit.target == ADVERSARY {
                self.stop = Stop::contact(hunt, check);
                let power = if self.stop.heavy { 1. } else { 0.6 };
                kick = kick + (front * 0.044 + Y * 0.051) * power;
            } else if hit.target as usize == slot {
                let away = feet - metres(hunt.state().boss.at, [0; 3]);
                kick = kick + (Y * 0.052 - away.unit() * 0.085);
            }
        }
        self.landing = self.landing.and_then(|mut l| {
            l.age += 1;
            (l.age < dust::LIFE).then_some(l)
        });
        if before.body.support().is_none()
            && member.body.support().is_some()
            && before.body.vertical() < 0
        {
            let speed = -before.body.vertical() as f32 * 60. / METRE as f32;
            self.landing = Some(Landing {
                at: feet,
                age: 0,
                seed: tick ^ (slot as u32).wrapping_mul(0x85eb_ca6b),
                strength: (speed / 9.).clamp(0.2, 1.),
            });
            // Preserve some of the airborne flare when the rig switches to planted boots.
            self.cape.offset = self.cape.offset - front * 0.36 + Y * 0.10;
        }

        let inertia = self.velocity - step;
        self.velocity = step;
        let turn = front - forward(before);
        let mut sweep = V::default();
        if let Some(a) = member.swing {
            let open = a.start + u32::from(hunt.weapon(a.heavy).windup);
            if tick > open
                && let (Some(now), Some(last)) =
                    (hunt.blade(member, tick), hunt.blade(member, tick - 1))
            {
                let travel = metres(now.volume.at, [0; 3]) - metres(last.volume.at, [0; 3]);
                let side = front.cross(Y);
                sweep = side * travel.dot(side) + Y * (travel.1 * 0.58);
            }
        }
        // Tip motion is measured relative to the same root at both samples.
        // A lighter feather reverses sooner than the heavier mantle.
        let load = inertia + limit(turn, 0.42) * 0.4 + kick;
        self.cape
            .step(limit(load * 0.77 - sweep * 0.065, 0.16), 0.069, 0.82, 0.41);
        self.feather
            .step(limit(load * 1.03 - sweep * 0.08, 0.19), 0.205, 0.78, 0.30);
        let back = -front;
        let bend = self.cape.offset;
        self.cape.offset =
            bend + back * (-0.094 - bend.dot(back)).max(0.) + Y * (-0.108 - bend.1).max(0.);
    }
}

#[derive(Default)]
pub struct Track {
    actors: [Actor; PLAYERS],
    guardian: Stop,
}

impl Track {
    pub fn advance(&mut self, before: &State, hunt: &Hunt, checks: &[Check]) {
        if before.round != hunt.state().round {
            *self = Self::default();
            return;
        }
        let boss = hunt.state().boss;
        if let Some(cast) = boss.cast
            && boss.hp > 0
        {
            let prior = before.boss.cast.filter(|c| c.start == cast.start);
            if prior.is_none() {
                self.guardian = Stop::default();
            }
            self.guardian.age = self.guardian.age.saturating_add(1);
            // One sweep may hit several players. Only the first accepted hit arrests it.
            if prior.is_none_or(|c| c.hit == 0)
                && let Some(hit) = checks
                    .iter()
                    .find(|c| c.result == Decision::Hit && c.candidate.attacker == ADVERSARY)
            {
                let remaining = hunt
                    .pattern(cast.index)
                    .active
                    .saturating_sub(hit.candidate.sample);
                self.guardian = Stop {
                    age: 0,
                    span: remaining.min(u16::from(MAX_HITSTOP) * 3) as u8,
                    heavy: true,
                };
            }
        } else {
            self.guardian = Stop::default();
        }
        for (slot, actor) in self.actors.iter_mut().enumerate() {
            actor.step(slot, &before.members[slot], hunt, checks);
        }
    }

    pub fn guardian_lag(&self, style: Style) -> u8 {
        self.guardian.lag(style.hitstop_ticks)
    }

    pub fn sample(&self, style: Style) -> [Response; PLAYERS] {
        std::array::from_fn(|i| {
            let actor = &self.actors[i];
            Response {
                lag: actor.stop.lag(style.hitstop_ticks),
                mantle: actor.cape.offset * (f32::from(style.mantle_percent) * 0.01),
                plume: actor.feather.offset * (f32::from(style.plume_percent) * 0.01),
            }
        })
    }

    pub fn paint(
        &self,
        style: Style,
        mesh: &mut Mesh,
        wind: &Volume,
        lens: Lens,
        fall: impl Iterator<Item = Landing>,
    ) -> Vec<u8> {
        if style.dust_percent == 0 {
            return Vec::new();
        }
        dust::paint(
            mesh,
            wind,
            self.actors
                .iter()
                .filter_map(|a| a.landing)
                .chain(fall.filter(|s| s.age < dust::LIFE)),
            f32::from(style.dust_percent) * 0.01,
            lens,
        )
    }

    pub fn describe(&self, style: Style) -> Value {
        let slots = self
            .sample(style)
            .into_iter()
            .enumerate()
            .map(|(slot, v)| {
                let landing = self.actors[slot]
                    .landing
                    .filter(|_| style.dust_percent != 0)
                    .map(|l| {
                        json!({
                            "at_m": l.at.array(),
                            "age_ticks": l.age,
                            "strength": l.strength,
                        })
                    });
                json!({
                    "slot": slot,
                    "swing_lag_ticks": v.lag,
                    "mantle_delta_m": v.mantle.array(),
                    "plume_delta_m": v.plume.array(),
                    "dust": landing,
                })
            })
            .collect::<Vec<_>>();
        json!({"guardian_lag_ticks":self.guardian_lag(style), "fighters":slots})
    }
}

#[cfg(test)]
mod tests;
