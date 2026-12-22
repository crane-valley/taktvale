//! Pose the free hand from the current objective and confirmed pickups.
mod wood;
use super::*;

pub(super) fn stack(m: &mut Mesh, base: V) {
    wood::bundle(m, base + Y * 0.223, Z, 1.);
}
use crate::actors::{self, Reach, Walker};
use serde::{Deserialize, Serialize};
use taktvale_action::frontier::{Effect, Events};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub approach_m: f32,
    pub crouch_m: f32,
    pub lift_ticks: u32,
    pub stow_ticks: u32,
}

impl Style {
    pub fn check(self) -> Result<()> {
        ensure!(
            (1.5..=3.5).contains(&self.approach_m)
                && (0.0..=0.32).contains(&self.crouch_m)
                && (4..=48).contains(&self.lift_ticks)
                && (4..=48).contains(&self.stow_ticks),
            "Invalid pickup approach, crouch or timing"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    site: usize,
    boundary: u32,
    at: Cell,
}

#[derive(Default)]
pub struct Pickups([Option<Contact>; 4]);

impl Pickups {
    pub fn advance(&mut self, game: &Game, events: &Events) {
        let state = game.state();
        if !matches!(state.stage, Stage::Explore | Stage::Return) {
            *self = Self::default();
            return;
        }
        for receipt in &events.actions {
            if let (Effect::Gathered, Some(site)) = (receipt.effect, receipt.site) {
                let slot = receipt.slot as usize;
                if slot >= self.0.len()
                    || !game.mission().land.sites.get(site).is_some_and(|p| {
                        matches!(p.kind, Kind::Timber | Kind::Berries | Kind::Stone)
                    })
                {
                    continue;
                }
                self.0[slot] = Some(Contact {
                    site,
                    boundary: state.tick,
                    at: state.team[slot].at,
                });
            }
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Approach,
    Lift,
    Stow,
}

#[derive(Debug, Serialize)]
pub struct Gesture {
    pub slot: usize,
    pub site: usize,
    pub kind: Kind,
    pub phase: Phase,
    pub acquired: Option<u32>,
    pub weight: f32,
    pub glove_m: [f32; 3],
    pub glove_uv: Option<(f32, f32)>,
    pub item_m: Option<[f32; 3]>,
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

struct Action {
    contact: Contact,
    phase: Phase,
    weight: f32,
    contact_age: Option<u32>,
    lift: f32,
    stow: f32,
}

impl Pickups {
    fn action(&self, trip: &Trip<'_>, slot: usize, style: Style) -> Option<Action> {
        let game = trip.game();
        let state = game.state();
        if !matches!(state.stage, Stage::Explore | Stage::Return) {
            return None;
        }
        if let Some(contact) = self.0[slot]
            && contact.site < game.mission().land.sites.len()
            && let Some(age) = state.tick.checked_sub(contact.boundary)
            && age < style.lift_ticks + style.stow_ticks
        {
            let stow = ease(age.saturating_sub(style.lift_ticks) as f32 / style.stow_ticks as f32);
            return Some(Action {
                contact,
                phase: if age < style.lift_ticks {
                    Phase::Lift
                } else {
                    Phase::Stow
                },
                weight: 1. - stow,
                contact_age: Some(age),
                lift: ease(age as f32 / style.lift_ticks as f32),
                stow,
            });
        }
        let site = game.next_site(slot)?;
        let resource = &game.mission().land.sites[site];
        if !matches!(resource.kind, Kind::Timber | Kind::Berries | Kind::Stone)
            || state.renew[site] > game.wildlife().tick()
        {
            return None;
        }
        let at = state.team[slot].at;
        let delta = trip.chart.cell(resource.at) - trip.chart.feet(at);
        let d = V(delta.0, 0., delta.2).length();
        let weight = ease((style.approach_m - d) / (style.approach_m - 0.98));
        (weight > 0.).then_some(Action {
            contact: Contact {
                site,
                boundary: state.tick,
                at,
            },
            phase: Phase::Approach,
            weight,
            contact_age: None,
            lift: 0.,
            stow: 0.,
        })
    }
}

pub(super) struct Performance<'a> {
    pub style: Style,
    pub history: &'a Pickups,
    pub lens: Lens,
    pub gestures: &'a mut Vec<Gesture>,
}

impl Performance<'_> {
    pub(super) fn dress(&mut self, trip: &Trip<'_>, model: &mut Mesh, id: u64, pose: &Walker) {
        let Some(slot) = (1..=4).contains(&id).then(|| (id - 1) as usize) else {
            return actors::traveller(model, pose);
        };
        let Some(a) = self.history.action(trip, slot, self.style) else {
            return actors::traveller(model, pose);
        };
        let site = &trip.game().mission().land.sites[a.contact.site];
        let target = trip.chart.cell(site.at);
        let start = trip.chart.feet(a.contact.at);
        let delta = target - start;
        let lean = a.weight * (1. - a.lift);
        let mut yaw = pose.yaw;
        if delta.0.abs() + delta.2.abs() > 0.04 {
            let turn = (-delta.0).atan2(-delta.2) - yaw;
            yaw += turn.sin().atan2(turn.cos()) * lean;
        }
        let front = (-Z).offset(yaw);
        let left = -X.offset(yaw);
        let height = match site.kind {
            Kind::Timber => 0.68,
            Kind::Stone => 0.83,
            _ => 0.94,
        };
        let work = Walker {
            feet: pose.feet,
            time: pose.time,
            yaw,
            stride: pose.stride,
            air: pose.air,
            cloak: pose.cloak,
            swing: pose.swing,
            blade_tip: pose.blade_tip,
            lower: self.style.crouch_m * lean,
        };
        let floor =
            pose.feet + Y * (height + delta.1.clamp(-0.18, 0.18)) + front * 0.82 + left * 0.14;
        let carry = pose.feet + Y * 1.18 + front * 0.29 + left * 0.42;
        let hip = pose.feet + Y * 0.82 - front * 0.07 + left * 0.36;
        let hand = Reach {
            toward: floor.blend(carry, a.lift).blend(hip, a.stow),
            weight: a.weight,
            lean: 0.32 * lean,
        };
        let glove = actors::pose_traveller(model, &work, Some(&hand));
        let item = a.contact_age.and_then(|_| {
            let center = glove + Y * 0.095 + front * 0.066;
            let scale = 1. - ease((a.stow - 0.36) / 0.64);
            if scale > 0.05 {
                parcel(model, site.kind, center, front, left, scale);
                Some(center.array())
            } else {
                None
            }
        });
        self.gestures.push(Gesture {
            slot,
            site: a.contact.site,
            kind: site.kind,
            phase: a.phase,
            acquired: a.contact_age.map(|_| a.contact.boundary),
            weight: a.weight,
            glove_m: glove.array(),
            glove_uv: self.lens.project(glove),
            item_m: item,
        });
    }
}

fn parcel(m: &mut Mesh, kind: Kind, p: V, front: V, left: V, s: f32) {
    match kind {
        Kind::Timber => wood::bundle(m, p, left + Y * 0.19 + front * 0.35, 0.295 * s),
        Kind::Stone => {
            for side in [-1., 1.] {
                let a = p + left * (0.047 * s * side);
                let b = a + (Y * 0.155 + left * (0.075 * side)) * s;
                m.taper(
                    a - Y * (0.084 * s),
                    b,
                    [0.065 * s, 0.092 * s],
                    5,
                    0x32a498,
                    21.,
                );
                m.taper(b, b + Y * (0.09 * s), [0.092 * s, 0.], 5, 0x92fff2, 21.);
            }
        }
        Kind::Berries => {
            for d in [-front * 0.061, front * 0.064, left * 0.07, Y * 0.078] {
                m.stone(p + d * s, V(0.071, 0.078, 0.069) * s, 6, 0xff4532, 22.);
            }
            m.stone(
                p + (left * 0.058 + Y * 0.145) * s,
                V(0.13, 0.04, 0.064) * s,
                6,
                0x8ccf32,
                11.,
            );
        }
        _ => {}
    }
}
