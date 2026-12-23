use super::{Mode, aim, beast, kinetics, streak, units};
use crate::{
    actors::{self, Walker},
    math::*,
    mesh::*,
};
use taktvale_action::hunt::{ADVERSARY, Check, Decision, Hunt, Pattern, Sphere, Zone};

pub const COATS: [u32; 4] = [0xfe582e, 0x4696df, 0x51bd81, 0xb66ade];
pub const TINT: [u32; 4] = [0xff9974, 0x76d0ff, 0x7af3a1, 0xdcadff];
const DANGER: u32 = 0xff552a;
const AMBER: u32 = 0xffca58;

#[derive(Clone, Copy)]
pub struct Effect {
    pub tick: u32,
    pub at: V,
    pub damage: u16,
    pub target: u8,
    pub colour: u32,
    pub(super) contact: streak::Contact,
    pub(super) push: V,
}
pub(super) fn update(
    h: &Hunt,
    tick: u32,
    checks: &[Check],
    effects: &mut Vec<Effect>,
    trails: &mut [streak::Trail; 4],
) {
    let s = h.state();
    let zones = h.zones(s.boss, tick);
    effects.retain(|fx| tick.saturating_sub(fx.tick) < crate::particles::CONTACT_TICKS);
    for (trail, member) in trails.iter_mut().zip(&s.members) {
        trail.update(h, member, tick);
    }
    for check in checks.iter().filter(|v| v.result == Decision::Hit) {
        let hit = check.candidate;
        let (at, colour) = match hit.zone {
            Zone::Crown => (units(zones.crown.at) + Y * 0.92, AMBER),
            Zone::Shell => {
                let q = units(s.members[hit.attacker as usize].body.feet().world());
                let p = units(zones.shell.at);
                (
                    p + (q - p).unit() * 1.85 + Y * 0.56,
                    TINT[hit.attacker as usize],
                )
            }
            Zone::Body => (
                units(s.members[hit.target as usize].body.feet().world()) + Y * 1.64,
                DANGER,
            ),
        };
        effects.push(Effect {
            tick,
            at,
            damage: hit.damage,
            colour,
            target: hit.target,
            contact: streak::Contact::new(check),
            push: kinetics::impulse(h, tick, check),
        });
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct GuardianPose {
    pub turn_deg: f32,
    pub pitch_deg: f32,
    pub jaw_deg: f32,
    pub bell_deg: f32,
    pub lift_percent: f32,
}

pub const MAX_HITSTOP: u8 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Response {
    pub lag: u8,
    pub mantle: V,
    pub plume: V,
}

pub trait FallenGuardian {
    fn draw(&self, mesh: &mut Mesh);
}

#[derive(Clone, Copy, Default)]
pub struct Presentation<'a> {
    pub fallen: Option<&'a dyn FallenGuardian>,
    pub guardian: GuardianPose,
    pub guardian_lag: u8,
    pub style: kinetics::Style,
    pub fighters: [Response; 4],
}

#[derive(Default)]
pub struct Encounter {
    stride: [f32; 4],
    trails: [streak::Trail; 4],
    effects: Vec<Effect>,
}
impl Encounter {
    pub fn advance(&mut self, before: &taktvale_action::hunt::State, h: &Hunt, checks: &[Check]) {
        for (i, member) in h.state().members.iter().enumerate() {
            let d =
                units(member.body.feet().world()) - units(before.members[i].body.feet().world());
            let step = d.0.hypot(d.2);
            self.stride[i] = stride(self.stride[i], step);
        }
        update(
            h,
            h.state().tick.saturating_sub(1),
            checks,
            &mut self.effects,
            &mut self.trails,
        );
    }
    pub fn compose(&self, h: &Hunt, slot: usize, mode: Mode, markers: bool) -> Mesh {
        self.compose_with_pose(
            h,
            slot,
            mode,
            markers,
            GuardianPose::default(),
            kinetics::Style::default(),
        )
    }

    pub fn compose_with_pose(
        &self,
        h: &Hunt,
        slot: usize,
        mode: Mode,
        markers: bool,
        pose: GuardianPose,
        style: kinetics::Style,
    ) -> Mesh {
        self.present(
            h,
            slot,
            mode,
            markers,
            Presentation {
                guardian: pose,
                style,
                ..Default::default()
            },
        )
    }

    pub fn present(
        &self,
        h: &Hunt,
        slot: usize,
        mode: Mode,
        markers: bool,
        motion: Presentation<'_>,
    ) -> Mesh {
        self.team(h, slot).compose(mode, markers, motion)
    }

    pub(super) fn team<'a>(&'a self, h: &'a Hunt, slot: usize) -> Team<'a> {
        Team {
            hunt: h,
            slot,
            trails: &self.trails,
            effects: &self.effects,
            stride: self.stride,
        }
    }
}
pub(super) fn stride(old: f32, step: f32) -> f32 {
    if (0.001..0.5).contains(&step) {
        (old + step * 3.2).rem_euclid(std::f32::consts::TAU)
    } else {
        0.
    }
}
pub(super) struct Team<'a> {
    pub(super) hunt: &'a Hunt,
    pub(super) stride: [f32; 4],
    pub(super) trails: &'a [streak::Trail; 4],
    pub(super) effects: &'a [Effect],
    pub(super) slot: usize,
}
impl Team<'_> {
    fn flash(&self, slot: u8, tick: u32) -> bool {
        self.effects
            .iter()
            .any(|e| e.target == slot && tick - e.tick < 3)
    }

    pub(super) fn wind(&self, gusts: &mut Vec<crate::wind::Gust>) {
        let h = self.hunt;
        let tick = h.state().tick.saturating_sub(1);
        gusts.extend(self.trails.iter().filter_map(|t| t.gust(tick)));
        gusts.extend(guardian_wind(h, tick));
        for fx in self
            .effects
            .iter()
            .filter(|fx| tick.saturating_sub(fx.tick) < 14)
        {
            let age = tick.saturating_sub(fx.tick) as f32;
            gusts.push(crate::wind::Gust::wave(
                "contact",
                fx.contact.point,
                0.24 + age * 0.19,
                2.35,
                (1. - age / 14.) * 9.,
            ));
        }
    }

    pub(super) fn fighter(
        &self,
        m: &mut Mesh,
        i: usize,
        style: kinetics::Style,
        response: Response,
        debug: bool,
    ) -> (u32, Option<V>) {
        let h = self.hunt;
        let tick = h.state().tick.saturating_sub(1);
        let member = &h.state().members[i];
        let p = units(member.body.feet().world());
        let tint = TINT[i];
        let facing = aim(member.aim);
        let dodge = tick < member.dodge_until;
        let hp = member.hp;
        let colour = if !member.online {
            0x73869a
        } else if self.flash(i as u8, tick) {
            0xffdf9a
        } else {
            COATS[i]
        };
        // Contact views, footwork, reactions and the shared wind field stay on the live clock.
        let swing_tick = match member.swing {
            Some(a) if !debug => tick
                .saturating_sub(u32::from(response.lag.min(MAX_HITSTOP)))
                .max(a.start),
            _ => tick,
        };
        let mut swing = 0.;
        let mut blade_tip = None;
        if let Some(a) = member.swing {
            let w = h.weapon(a.heavy);
            let age = swing_tick.saturating_sub(a.start);
            let stretch = (age as f32 / w.windup as f32).min(1.);
            let f = aim(a.aim);
            let side = f.cross(Y);
            let first = p + f * 0.5 + side * 0.86 + Y * 0.54;
            let ready = if a.heavy {
                p - f * 0.67 + side * 0.5 + Y * 2.39
            } else {
                p + side * 1.38 + Y * 1.19
            };
            if age < u32::from(w.windup) {
                swing = 0.94 * stretch;
                blade_tip = Some(first.blend(ready, stretch));
            } else if let Some(path) = h.blade(member, swing_tick) {
                let tip = units(path.volume.at);
                swing = 1.;
                blade_tip = Some(tip);
                if debug {
                    volume(m, path.volume, tint);
                    m.rod(tip, p + Y, 0.024, tint, WIRE);
                }
            } else {
                let t0 = a.start + u32::from(w.windup) + w.path.len() as u32;
                let release = ((swing_tick - t0) as f32 / w.recovery as f32).min(1.);
                let last = h.blade(member, t0 - 1).unwrap();
                swing = 1. - release;
                blade_tip = Some(units(last.volume.at).blend(first, release));
            }
        }
        if debug {
            actors::capsule(m, p)
        } else {
            let mut body = Walker {
                feet: p,
                time: swing_tick as f32 / 60.,
                lower: if hp == 0 {
                    0.405
                } else if dodge {
                    0.278
                } else {
                    0.
                },
                yaw: (-facing.0).atan2(-facing.2),
                stride: self.stride[i],
                air: member.body.support().is_none(),
                cloak: colour,
                swing,
                blade_tip,
            };
            let mut effort = kinetics::perform(style, h, i, swing_tick, self.effects, &mut body);
            effort.mantle = response.mantle;
            effort.plume = response.plume;
            actors::fight(m, &body, &effort);
        }
        (swing_tick, blade_tip)
    }

    pub(super) fn compose(&self, mode: Mode, markers: bool, motion: Presentation<'_>) -> Mesh {
        self.compose_parts(mode, markers, motion).0
    }

    pub(super) fn compose_parts(
        &self,
        mode: Mode,
        markers: bool,
        motion: Presentation<'_>,
    ) -> (Mesh, u32) {
        let mut m = Mesh::default();
        let h = self.hunt;
        let tick = h.state().tick.saturating_sub(1);
        let state = h.state();
        let boss = state.boss;
        self.wind(&mut m.gusts);
        let debug = mode == Mode::Contact;
        if debug {
            let zones = h.zones(boss, tick);
            volume(&mut m, zones.shell, 0x76d4e9);
            volume(&mut m, zones.crown, AMBER);
        } else if boss.hp == 0
            && let Some(fallen) = motion.fallen
        {
            fallen.draw(&mut m);
        } else {
            let guardian_tick =
                tick.saturating_sub(u32::from(motion.guardian_lag.min(MAX_HITSTOP)));
            beast::draw(
                &mut m,
                h,
                guardian_tick,
                self.flash(ADVERSARY, tick),
                motion.guardian,
            );
        }
        let guardian = m.count();
        for (i, member) in state.members.iter().enumerate() {
            let p = units(member.body.feet().world());
            let tint = TINT[i];
            let active = i == self.slot;
            let facing = aim(member.aim);
            let dodge = tick < member.dodge_until;
            let hp = member.hp;
            let (swing_tick, blade_tip) =
                self.fighter(&mut m, i, motion.style, motion.fighters[i], debug);
            if markers || debug {
                let base = V(p.0, 0.039, p.2);
                m.halo(
                    base,
                    X,
                    Z,
                    if active { 0.64 } else { 0.46 },
                    if hp == 0 { DANGER } else { tint },
                    WIRE,
                );
                if active {
                    m.halo(base, X, Z, 0.72, 0xfff3cf, WIRE);
                    let right = facing.cross(Y);
                    m.tri(
                        [
                            base + facing * 1.02,
                            base + facing * 0.78 + right * 0.14,
                            base + facing * 0.78 - right * 0.14,
                        ],
                        Y,
                        tint,
                        WIRE,
                    );
                }
            }
            if !debug {
                self.trails[i].draw(
                    &mut m,
                    swing_tick,
                    tint,
                    if swing_tick == tick { None } else { blade_tip },
                );
                if dodge {
                    streak::dodge(&mut m, p, tick, tint);
                }
            }
        }
        if markers || debug {
            telegraph(&mut m, h, tick, debug);
        }
        if debug {
            for fx in self.effects.iter().filter(|fx| fx.tick == tick) {
                fx.contact.mark(&mut m);
            }
        } else {
            for fx in self.effects.iter().rev() {
                let light = m.lights.len() < 8;
                streak::impact(&mut m, fx, tick, light);
            }
        }
        (m, guardian)
    }
}

fn guardian_wind(h: &Hunt, tick: u32) -> Option<crate::wind::Gust> {
    use crate::wind::Gust;
    let boss = h.state().boss;
    if boss.hp == 0 {
        return None;
    }
    let cast = boss.cast?;
    let attack = h.pattern(cast.index);
    let frame = tick.checked_sub(cast.start + u32::from(attack.windup))?;
    let n = u32::from(attack.active) - 1;
    match attack.kind {
        Pattern::Sweep => {
            let p = units(h.hazard(boss, tick, cast.mark)?.volume.at);
            let near = if frame == 0 { tick + 1 } else { tick - 1 };
            let q = units(h.hazard(boss, near, cast.mark)?.volume.at);
            let direction = if frame == 0 { q - p } else { p - q };
            Some(Gust::jet("sweep", p, direction, 3.56, 11.))
        }
        Pattern::Crash => {
            // The hazard descends from 5 m by 8 m across its active interval.
            let age = frame.checked_sub((n * 5).div_ceil(8))?;
            if age >= 22 {
                return None;
            }
            let mark = units(cast.mark);
            let centre = V(mark.0, 0.18, mark.2);
            Some(Gust::wave(
                "crash",
                centre,
                age as f32 * 0.29,
                3.07,
                14. * (1. - age as f32 / 22.),
            ))
        }
        Pattern::Ripple => {
            let wave = h.hazard(boss, tick, cast.mark)?;
            let root = units(boss.at) + Y * (560. / 4096.);
            Some(Gust::wave(
                "ripple",
                root,
                (units(wave.volume.at) - root).length(),
                2.3,
                8.8,
            ))
        }
    }
}

fn volume(m: &mut Mesh, s: Sphere, c: u32) {
    let p = units(s.at);
    let r = s.radius as f32 / 4096.;
    for (a, b) in [(X, Z), (Y, Z), (X, Y)] {
        m.halo(p, a, b, r, c, WIRE)
    }
}
fn telegraph(m: &mut Mesh, h: &Hunt, tick: u32, debug: bool) {
    super::tells::draw(m, h, tick);
    if !debug {
        return;
    }
    let boss = h.state().boss;
    let Some(c) = boss.cast else {
        return;
    };
    if boss.hp == 0 {
        return;
    }
    for mbr in &h.state().members {
        if let Some(s) = h.hazard(boss, tick, mbr.body.feet().world()) {
            volume(m, s.volume, DANGER);
        }
        if h.pattern(c.index).kind != Pattern::Ripple {
            break;
        }
    }
}
