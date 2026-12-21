use super::{Battle, aim, beast, units};
use crate::{
    actors::{self, Walker},
    gpu::Mode,
    math::*,
    mesh::*,
};
use std::f32::consts::TAU;
use taktvale_action::hunt::{ADVERSARY, Hunt, Pattern, Sphere, Zone};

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
}
impl Battle {
    pub(super) fn highlight(&mut self) {
        let tick = self.display_tick();
        let h = self.timeline.hunt();
        let s = h.state();
        let zones = h.zones(s.boss, tick);
        self.effects.retain(|fx| tick.saturating_sub(fx.tick) < 35);
        for hit in &self.timeline.last().strikes {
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
            self.effects.push(Effect {
                tick,
                at,
                damage: hit.damage,
                colour,
                target: hit.target,
            });
        }
    }
    pub(super) fn bodies(&self, mode: Mode) -> Mesh {
        self.compose(mode, true)
    }
    pub(super) fn compose(&self, mode: Mode, markers: bool) -> Mesh {
        let mut m = Mesh::default();
        let tick = self.display_tick();
        let h = self.timeline.hunt();
        let state = h.state();
        let boss = state.boss;
        let flash = |slot| {
            self.effects
                .iter()
                .any(|e| e.target == slot && tick - e.tick < 3)
        };
        let debug = mode == Mode::Contact;
        if debug {
            let zones = h.zones(boss, tick);
            volume(&mut m, zones.shell, 0x76d4e9);
            volume(&mut m, zones.crown, AMBER);
        } else {
            beast::draw(&mut m, h, tick, flash(ADVERSARY));
        }
        for (i, member) in state.members.iter().enumerate() {
            let p = units(member.body.feet().world());
            let tint = TINT[i];
            let active = i == self.slot;
            let facing = aim(member.aim);
            let dodge = tick < member.dodge_until;
            let hp = member.hp;
            let colour = if !member.online {
                0x73869a
            } else if flash(i as u8) {
                0xffdf9a
            } else {
                COATS[i]
            };
            let mut swing = 0.;
            let mut blade_tip = None;
            if let Some(a) = member.swing {
                let w = h.weapon(a.heavy);
                let age = tick.saturating_sub(a.start);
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
                } else if let Some(path) = h.blade(member, tick) {
                    let tip = units(path.volume.at);
                    swing = 1.;
                    blade_tip = Some(tip);
                    if debug {
                        volume(&mut m, path.volume, tint);
                        m.rod(tip, p + Y, 0.024, tint, WIRE);
                    } else {
                        let from = |s| {
                            h.blade(member, s)
                                .map(|a| units(a.volume.at))
                                .unwrap_or(ready)
                        };
                        for k in 0..=path.frame.min(4) {
                            let t = tick - u32::from(k);
                            let u = from(t);
                            let v = from(t - 1);
                            let c = if k == 0 { 0xfff4b0 } else { tint };
                            let width = 0.074 - 0.012 * f32::from(k);
                            m.rod(u, v, width, c, GLOW);
                            m.rod(
                                u.blend(p + Y, 0.16),
                                v.blend(p + Y, 0.16),
                                width * 0.45,
                                c,
                                GLOW,
                            );
                        }
                        m.stone(tip, V(0.12, 0.101, 0.12), 6, 0xffed99, GLOW);
                    }
                } else {
                    let t0 = a.start + u32::from(w.windup) + w.path.len() as u32;
                    let release = ((tick - t0) as f32 / w.recovery as f32).min(1.);
                    let last = h.blade(member, t0 - 1).unwrap();
                    swing = 1. - release;
                    blade_tip = Some(units(last.volume.at).blend(first, release));
                }
            }
            if debug {
                actors::capsule(&mut m, p)
            } else {
                actors::traveller(
                    &mut m,
                    &Walker {
                        feet: p,
                        time: tick as f32 / 60.,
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
                    },
                );
            }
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
            if dodge {
                for j in 0..3 {
                    let age = (tick as f32 * 0.093 + j as f32 * 0.32).fract();
                    m.halo(p + Y * (age * 1.7), X, Z, 0.42 + age * 0.32, 0x99fff6, GLOW);
                }
            }
        }
        if markers || debug {
            telegraph(&mut m, h, tick, debug);
        }
        for fx in &self.effects {
            let age = (tick - fx.tick) as f32 / 60.;
            if age > 0.32 {
                continue;
            }
            for i in 0..9 {
                let dir = X.offset(TAU * i as f32 / 9. + fx.tick as f32);
                let vel = dir * (2. + (i % 3) as f32 * 1.17) + Y * (1. + (i % 4) as f32);
                let pt = fx.at + vel * age - Y * (age * age * 8.);
                m.taper(pt - vel * 0.057, pt, [0., 0.047], 4, fx.colour, GLOW);
            }
        }
        m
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
    let boss = h.state().boss;
    let Some(c) = boss.cast else { return };
    if boss.hp == 0 {
        return;
    }
    let step = h.pattern(c.index);
    let onset = c.start + u32::from(step.windup);
    if tick >= onset + u32::from(step.active) {
        return;
    }
    let p = units(boss.at) + Y * 0.044;
    let reach = step.reach as f32 / 4096.;
    let rad = step.radius as f32 / 4096.;
    let t = (tick.saturating_sub(c.start) as f32 / step.windup as f32).min(1.);
    let colour = if tick < onset { 0xff8929 } else { DANGER };
    let ring = |m: &mut Mesh, q: V, r: f32| {
        m.halo(q, X, Z, r, colour, GLOW);
        m.halo(q, X, Z, r + 0.083, colour, WIRE);
        if tick < onset {
            m.halo(q, X, Z, t * r, DANGER, WIRE)
        }
    };
    match step.kind {
        Pattern::Crash => {
            let q = units(c.mark) + Y * 0.04;
            ring(m, q, rad);
            let tip = if let Some(s) = h.hazard(boss, tick, [0; 3]) {
                units(s.volume.at)
            } else {
                q + Y * (6.3 - t)
            };
            m.taper(tip + Y * 1.68, tip, [0.43, 0.], 5, colour, GLOW);
            if tick >= onset {
                m.rod(q, tip, 0.154, DANGER, GLOW);
            }
        }
        Pattern::Sweep => {
            let front = aim(boss.aim);
            let across = front.cross(Y);
            let d = |i: u32| {
                let a = std::f32::consts::PI * i as f32 / 48.;
                front * a.sin() - across * a.cos()
            };
            for r in [(reach - rad).max(0.1), reach + rad] {
                for j in 0..48 {
                    let a = d(j) * r + p;
                    let b = d(j + 1) * r + p;
                    m.rod(a, b, 0.034, colour, WIRE);
                    if j % 4 == 0 {
                        m.rod(a, a + d(j) * 0.18, 0.025, colour, WIRE);
                    }
                }
            }
            let mut previous = None;
            for j in 0..u32::from(step.active) {
                let s = h.hazard(boss, onset + j, [0; 3]).unwrap();
                let tip = units(s.volume.at);
                if onset + j <= tick && tick < onset + j + 6 {
                    if let Some(prev) = previous {
                        m.rod(prev, tip, 0.15, DANGER, GLOW);
                    }
                    if onset + j == tick {
                        m.rod(p + Y * 1.1, tip, 0.08, AMBER, GLOW);
                        m.stone(tip, V(0.33, 0.42, 0.33), 7, AMBER, GLOW);
                    }
                }
                previous = Some(tip);
            }
        }
        Pattern::Ripple => {
            if tick < onset {
                ring(m, p, reach)
            } else {
                let r = reach * (tick - onset) as f32 / (step.active - 1) as f32;
                ring(m, p, r.max(0.075));
                for i in 0..44 {
                    let q = p + Z.offset(TAU * i as f32 / 44.) * r;
                    m.taper(q, q + Y * rad, [0.145, 0.], 4, 0xffcb49, GLOW);
                }
            }
        }
    }
    if debug {
        for mbr in &h.state().members {
            if let Some(s) = h.hazard(boss, tick, mbr.body.feet().world()) {
                volume(m, s.volume, DANGER);
            }
            if step.kind != Pattern::Ripple {
                break;
            }
        }
    }
}
