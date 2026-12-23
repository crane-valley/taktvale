//! Rebuild the couriers' movement, work and carried items from accepted inputs.
mod costume;
mod motion;
mod steps;
mod touches;
mod wood;
use super::*;

pub(super) fn stack(m: &mut Mesh, base: V) {
    wood::bundle(m, base + Y * 0.223, Z, 1.);
}
use crate::actors::{self, Walker};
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
pub struct Pickups {
    parcels: [Option<Contact>; 4],
    work: [Option<Contact>; 4],
    steps: [steps::Step; 4],
}

impl Pickups {
    pub fn advance(&mut self, game: &Game, events: &Events) {
        let state = game.state();
        if state.stage == Stage::Encounter {
            *self = Self::default();
            return;
        }
        for (slot, step) in self.steps.iter_mut().enumerate() {
            step.advance(game, slot);
        }
        if !matches!(state.stage, Stage::Explore | Stage::Return) {
            return;
        }
        for receipt in &events.actions {
            let slot = receipt.slot as usize;
            let Some(site) = receipt.site else { continue };
            let Some(person) = state.team.get(slot) else {
                continue;
            };
            let Some(resource) = game.mission().land.sites.get(site) else {
                continue;
            };
            let confirmed = Some(Contact {
                site,
                boundary: state.tick,
                at: person.at,
            });
            match (receipt.effect, resource.kind) {
                (Effect::Gathered, Kind::Timber | Kind::Stone | Kind::Berries) => {
                    self.parcels[slot] = confirmed
                }
                (Effect::Forged, Kind::Forge) | (Effect::Built, Kind::Hearth) => {
                    self.parcels[slot] = None;
                    self.work[slot] = confirmed
                }
                _ => continue,
            }
            self.steps[slot].face(resource.at);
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
        if let Some(contact) = self.parcels[slot]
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

#[derive(Clone, Copy)]
pub struct Travelers<'a> {
    pub style: Option<Style>,
    pub history: &'a Pickups,
    pub sparks: u16,
}

pub(super) struct Performance<'a> {
    pub players: Travelers<'a>,
    pub lens: Lens,
    pub gestures: &'a mut Vec<Gesture>,
}

impl Performance<'_> {
    pub(super) fn dress(&mut self, trip: &Trip<'_>, model: &mut Mesh, id: u64, pose: &Walker) {
        let Some(slot) = (1..=4).contains(&id).then(|| (id - 1) as usize) else {
            return actors::traveller(model, pose);
        };
        let Travelers {
            history,
            style,
            sparks,
        } = self.players;
        let step = &history.steps[slot];
        let action = style.and_then(|s| history.action(trip, slot, s));
        let task = motion::Task::new(trip, history, slot, action.as_ref(), style, pose);
        let courier = motion::Courier {
            trip,
            step,
            slot,
            task,
        };
        let hands = courier.pose(model, pose);
        if trip.at() > 0 {
            touches::footfalls(trip, model, step, slot);
        }
        if let Some(c) = history.work[slot] {
            touches::work(trip, model, c, sparks);
        }
        let Some(a) = action else {
            return;
        };
        let site = &trip.game().mission().land.sites[a.contact.site];
        let glove = hands[0];
        let item = a.contact_age.and_then(|age| {
            let near = if site.kind == Kind::Timber {
                glove.blend(hands[1], 0.5)
            } else {
                glove
            };
            let scale = 1. - ease((a.stow - 0.36) / 0.64);
            let grip = near + Y * (0.066 * scale);
            if scale > 0.05 {
                let front = (-Z).offset(task.yaw);
                let left = -X.offset(task.yaw);
                let center = if site.kind == Kind::Timber {
                    // Begin from the exact ground bundle on the receipt tick.
                    let u = ease((age as f32 / 7.).max(a.lift));
                    let start = trip.chart.cell(site.at) + Y * 0.223;
                    let p = start.blend(grip, u);
                    let axis = left + front * 0.052;
                    let end = if axis.2 < 0. { -axis } else { axis };
                    wood::bundle(model, p, Z.blend(end, u), (1. - 0.61 * u) * scale);
                    p
                } else {
                    let u = ease((age as f32 / 6.).max(a.lift));
                    let start = trip.chart.cell(site.at) + Y * 0.69;
                    let p = start.blend(grip, u) + Y * (0.12 * (1. - u) * u);
                    parcel(model, site.kind, p, front, left, (1.5 - 0.5 * u) * scale);
                    p
                };
                touches::reward(model, site.kind, center, age, scale, sparks);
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

impl Pickups {
    // The stage can illuminate one local light. Fade back to the selected
    // permanent lamp rather than displacing it until the last spark dies.
    pub(super) fn afterglow(&self, trip: &Trip<'_>, m: &mut Mesh, focus: V) {
        for strike in self.work.iter().flatten() {
            let ticks = trip.at().saturating_sub(strike.boundary);
            if ticks >= 24 {
                continue;
            }
            let Some(site) = trip.game().mission().land.sites.get(strike.site) else {
                continue;
            };
            if site.kind != Kind::Forge {
                continue;
            }
            let p = trip.chart.cell(site.at) + Y * 0.97;
            let pulse = ease((6. - (p - focus).length()) / 3.) * (1. - ticks as f32 / 24.).powi(2);
            if let Some(light) = m.lights.first_mut() {
                light.at = light.at.blend(p, pulse);
                light.tint = light.tint.blend(V::rgb(0xff964c), pulse);
                light.radius += (2.86 - light.radius) * pulse;
                light.intensity += (2.42 - light.intensity) * pulse;
            }
        }
    }
}
