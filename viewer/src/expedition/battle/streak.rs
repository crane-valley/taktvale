use super::{aim, models::Effect, units};
use crate::{math::*, mesh::*};
use std::f32::consts::{PI, TAU};
use taktvale_action::hunt::{Check, Hunt, Member, Zone};

#[derive(Clone, Copy)]
pub(super) struct Contact {
    pub point: V,
    axis: V,
    weapon: V,
    hurt: V,
    pub zone: Zone,
    id: u32,
}
impl Contact {
    pub fn mark(self, m: &mut Mesh) {
        let p = self.point;
        for (q, c) in [(self.weapon, 0xff9d63), (self.hurt, 0x4ee2fb)] {
            if (p - q).length() > 0.013 {
                m.rod(q, p, 0.009, c, WIRE);
            }
        }
        for d in [X, Y, Z] {
            m.rod(p - d * 0.141, p + d * 0.141, 0.012, 0xffffa4, WIRE);
        }
        m.stone(p, V(0.058, 0.058, 0.058), 7, 0xffffff, WIRE);
    }
    pub fn new(check: &Check) -> Self {
        let a = units(check.weapon.at);
        let b = units(check.hurt.at);
        let t = check.weapon.radius as f32 / (check.weapon.radius + check.hurt.radius) as f32;
        let hit = check.candidate;
        Self {
            point: a.blend(b, t),
            weapon: a,
            hurt: b,
            axis: if a == b { Y } else { (a - b).unit() },
            zone: hit.zone,
            id: hit.start.wrapping_mul(0xf35c1793)
                ^ (u32::from(hit.attacker) * 95)
                ^ (u32::from(hit.target) * 62)
                ^ u32::from(hit.window),
        }
    }
}

fn blade(m: &mut Mesh, p: V, line: V, width: V, tone: V) {
    let q = p + line * 0.27;
    let n = width.cross(line).unit();
    let tip = p + line;
    for (v, c) in [
        (p, tone * 1.27),
        (q + width, tone),
        (tip, tone * 0.78),
        (tip, tone * 0.78),
        (q - width, tone),
        (p, tone * 1.27),
    ] {
        m.vertex(v, n, c, GLOW);
    }
}

pub fn impact(m: &mut Mesh, fx: &Effect, tick: u32, light: bool) {
    let age = (tick - fx.tick) as f32;
    if age >= 20. {
        return;
    }
    let contact = fx.contact;
    let t = age / 60.;
    let c = match contact.zone {
        Zone::Crown => 0xffbf52,
        Zone::Shell => fx.colour,
        Zone::Body => 0xff5532,
    };
    let colour = V::rgb(c);
    let g = 1. - age * 0.05;
    let axis = contact.axis;
    let a = axis.cross(if axis.1.abs() < 0.88 { Y } else { Z }).unit();
    let b = axis.cross(a);
    let mut rng = Noise::seed(contact.id);
    let p = contact.point;
    let scale = if contact.zone == Zone::Crown {
        1.
    } else {
        0.78
    };
    if age < 6. {
        let hot = 1. - age / 6.;
        if light {
            m.light(p + axis * 0.24, 3.24, c, 2.68 * hot * hot);
        }
        let flare = |s: f32| a * s.cos() + b * s.sin();
        let radius = (0.61 + age * 0.142) * scale;
        let origin = p + axis * (0.26 + age * 0.051);
        for i in 0..46 {
            if matches!(i % 12, 8..=11) {
                continue;
            }
            let t = i as f32 * TAU / 46. + age * 0.18;
            let u = flare(t);
            let v = flare(t + TAU / 46.);
            let s = 0.028 * hot;
            let q = origin + u * radius;
            let z = origin + v * radius;
            m.quad([q - u * s, z - v * s, z + v * s, q + u * s], axis, c, GLOW);
        }
        for j in 0..10 {
            let tilt = j as f32 * (TAU / 10.) + 0.46;
            let dir = a * tilt.cos() + b * tilt.sin();
            let l = scale * hot * if j % 2 == 0 { 1.018 } else { 0.47 };
            blade(
                m,
                p,
                dir * l + axis * (l * 0.36),
                dir.cross(axis) * 0.041 * hot,
                V::rgb(0xffedaa) * 1.36,
            );
        }
    }
    let count = if contact.zone == Zone::Crown { 26 } else { 16 };
    for k in 0..count {
        let angle = k as f32 * 2.39996 + rng.next() * 0.33;
        let dir = a * angle.cos() + b * angle.sin();
        let outward = dir * rng.between(0.54, 1.26) + axis * rng.between(0.16, 0.99);
        let v = outward * rng.between(3.3, 8.6) * scale + Y * rng.between(0.37, 2.52);
        let foot = p + v * (t + 0.048) - Y * (12.2 * t * t);
        let velocity = v - Y * (24.4 * t);
        let width = (0.006 + rng.next() * 0.019) * g;
        let l = (0.019 + 0.056 * rng.next()) * g;
        if foot.1 < 0.029 {
            continue;
        }
        let shade = colour.blend(V::rgb(0xfff6d2), rng.between(0.11, 0.62)) * (0.79 + 0.46 * g);
        blade(m, foot, velocity * l, axis.cross(dir) * width, shade);
        blade(
            m,
            foot,
            velocity * l,
            dir.cross(velocity).unit() * width,
            shade,
        );
    }
}

#[derive(Clone, Copy)]
struct Sample {
    tick: u32,
    swing: u32,
    window: u8,
    tip: V,
    pivot: V,
    heavy: bool,
}

#[derive(Default)]
pub(super) struct Trail(Vec<Sample>);

impl Trail {
    pub fn update(&mut self, h: &Hunt, member: &Member, tick: u32) {
        self.0.retain(|s| tick.saturating_sub(s.tick) < 6);
        if member.hp == 0 {
            self.0.clear();
            return;
        }
        if h.state().boss.hp == 0 {
            return;
        }
        let (Some(swing), Some(frame)) = (member.swing, h.blade(member, tick)) else {
            return;
        };
        let tip = units(frame.volume.at);
        let right = aim(swing.aim).cross(Y);
        let pivot = units(member.body.feet().world()) + Y * 1.24 + right * 0.23;
        self.0.push(Sample {
            tick,
            swing: swing.start,
            window: frame.window,
            heavy: swing.heavy,
            tip,
            pivot,
        });
    }

    pub(super) fn gust(&self, tick: u32) -> Option<crate::wind::Gust> {
        let (tip, rest) = self.0.split_last()?;
        let age = tick.checked_sub(tip.tick)?;
        if age >= 6 {
            return None;
        }
        let blade = tip.tip - tip.pivot;
        let sweep = rest
            .last()
            .filter(|a| a.tick + 1 == tip.tick && a.swing == tip.swing && a.window == tip.window)
            .map_or(blade, |a| tip.tip - a.tip);
        let speed = if tip.heavy { 10.4 } else { 7.9 };
        let dir = if sweep.length() > 0.01 {
            sweep.unit()
        } else {
            blade.unit()
        };
        let centre = tip.pivot.blend(tip.tip, 0.68) + dir * (age as f32 * 0.117);
        Some(crate::wind::Gust::jet(
            "blade",
            centre,
            dir,
            2.68,
            speed * (1. - age as f32 / 6.),
        ))
    }

    pub fn draw(&self, m: &mut Mesh, tick: u32, tint: u32) {
        let gold = V::rgb(0xffe597);
        let base = V::rgb(tint);
        let tone = base.blend(gold, 0.22);
        let point = |s: Sample| {
            let heat = 1. - (tick - s.tick) as f32 / 6.;
            let inward = (s.pivot - s.tip).unit();
            let w = heat * heat;
            (s.tip, inward, w)
        };
        for ab in self.0.windows(2) {
            let a = ab[0];
            let b = ab[1];
            if a.tick + 1 != b.tick || a.swing != b.swing || a.window != b.window {
                continue;
            }
            let (p, u, i) = point(a);
            let (q, v, j) = point(b);
            for (edge, depth, c, highlight) in [
                (0., 0.044, tone * 1.25, V::rgb(0xfffbe6) * 1.33),
                (0.044, 0.143, tone * 0.71, tone * 1.18),
                (0.191, 0.206, tone, tone * 1.12),
            ] {
                let mut rail = |s: f32, t: f32| {
                    let at = p.blend(q, s);
                    let width = i * (1. - s) + j * s;
                    let offset = u.blend(v, s) * width;
                    let normal = (q - p).cross(offset).unit();
                    let pos = at + offset * (edge * (1. - t) + depth * t);
                    let colour = highlight.blend(c, t) * (0.73 + 0.27 * width);
                    m.vertex(pos, normal, colour, GLOW);
                };
                for (s, t) in [(0., 0.), (1., 0.), (1., 1.), (0., 0.), (1., 1.), (0., 1.)] {
                    rail(s, t);
                }
            }
        }
        if let Some(last) = self.0.last().filter(|s| s.tick == tick) {
            let p = last.tip;
            for d in [X, Y, -X, -Y] {
                blade(m, p, d * 0.151, d.cross(Z) * 0.024, gold * 1.47);
                blade(m, p, d * 0.151, Z * 0.024, gold * 1.47);
            }
        }
    }
}

pub fn dodge(m: &mut Mesh, p: V, tick: u32, tint: u32) {
    let colour = V::rgb(tint).blend(V::rgb(0x92fffb), 0.61);
    for j in 0..4 {
        let a = TAU * j as f32 / 4. + tick as f32 * 0.276;
        let start = p + Y * (0.09 + 0.11 * j as f32);
        let path = |i: usize| {
            let t = i as f32 / 14.;
            let d = Z.offset(a + t * 2.89);
            let r = (t * PI).sin();
            let q = start + d * (0.49 + r * 0.28) + Y * t * 0.872;
            (q, d * r * 0.027 + Y * r * 0.011)
        };
        for i in 0..14 {
            let (q, x) = path(i);
            let (r, y) = path(i + 1);
            for v in [q - x, q + x, r + y, r + y, r - y, q - x] {
                m.vertex(v, Y, colour, GLOW);
            }
        }
    }
}
