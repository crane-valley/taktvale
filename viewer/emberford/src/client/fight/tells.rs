use super::{aim, units};
use crate::client::{math::*, mesh::*};
use std::f32::consts::{PI, TAU};
use taktvale_expedition::hunt::{Boss, Hunt, Pattern};

const LEMON: u32 = 0xffdf73;
const AMBER: u32 = 0xff9936;
const RED: u32 = 0xff4123;
const CREAM: u32 = 0xfff7cd;
const INK: u32 = 0x752132;

fn band(m: &mut Mesh, a: V, b: V, out: V, end: V, c: u32, material: f32) {
    m.quad([a - out, b - end, b + end, a + out], Y, c, material);
}
fn segment(m: &mut Mesh, p: V, a: V, b: V, r: f32, hot: bool) {
    if r <= 0.01 {
        return;
    }
    let q = p + a * r;
    let z = p + b * r;
    let w = 0.058f32.min(r * 0.44);
    band(m, q, z, a * w, b * w, INK, WIRE);
    band(
        m,
        q + Y * 0.007,
        z + Y * 0.007,
        a * w * 0.62,
        b * w * 0.62,
        if hot { RED } else { AMBER },
        WIRE,
    );
    if hot {
        band(
            m,
            q + Y * 0.009,
            z + Y * 0.009,
            a * w * 0.18,
            b * w * 0.18,
            LEMON,
            GLOW,
        );
    }
}

fn chevron(m: &mut Mesh, p: V, f: V, r: V, c: u32) {
    for s in [r, -r] {
        m.quad(
            [p + f, p + s, p + s * 0.84 - f * 0.28, p + f * 0.29],
            Y,
            c,
            WIRE,
        );
    }
}

fn ring(m: &mut Mesh, p: V, r: f32, charge: f32, active: bool) {
    let d = |i: usize| Z.offset(TAU * (i % 96) as f32 / 96.);
    for i in 0..96 {
        let a = d(i);
        let b = d(i + 1);
        segment(m, p, a, b, r, active);
        if i % 6 == 0 && r > 1.05 {
            chevron(
                m,
                p + a * (r + 0.24),
                -a * 0.118,
                a.cross(Y) * 0.092,
                if active { LEMON } else { AMBER },
            );
        }
        let fill = r * charge;
        if !active && fill > 0.07 && i % 8 < 6 {
            band(
                m,
                p + a * fill + Y * 0.017,
                p + b * fill + Y * 0.017,
                a * 0.017,
                b * 0.017,
                RED,
                GLOW,
            );
        }
    }
}

fn sweep_arc(m: &mut Mesh, h: &Hunt, boss: Boss, tick: u32, start: u32, reach: f32, radius: f32) {
    let p = units(boss.at) + Y * 0.046;
    let front = aim(boss.aim);
    let side = front.cross(Y);
    let d = |j: usize| {
        let (s, c) = (PI * j as f32 / 64.).sin_cos();
        front * s - side * c
    };
    let hot = tick >= start;
    for j in 0..64 {
        let a = d(j);
        let b = d(j + 1);
        for r in [reach - radius, reach + radius] {
            segment(m, p, a, b, r, hot);
        }
        if j % 4 == 0 {
            let tangent = a.cross(Y);
            let z = p + a * (reach + radius + 0.172);
            chevron(
                m,
                z,
                tangent * 0.154,
                a * 0.095,
                if hot { LEMON } else { AMBER },
            );
        }
    }
    if !hot {
        return;
    }
    let pos = |t| units(h.hazard(boss, t, [0; 3]).unwrap().volume.at);
    let tip = pos(tick);
    let radial = |q: V| V(q.0 - p.0, 0., q.2 - p.2).unit();
    let dir = radial(tip);
    let tangent = dir.cross(Y);
    let at = |q: V, offset: f32| q + radial(q) * offset;
    for k in 0..(tick - start).min(7) {
        let q = pos(tick - k);
        let r = pos(tick - k - 1);
        let w = 1. - k as f32 / 7.;
        let end = w - 1. / 7.;
        for (off, thick, colour) in [
            (0., 0.104, 0xff6021),
            (0.115, 0.019, 0xffea81),
            (-0.137, 0.027, 0xffa930),
        ] {
            let a = at(q, off);
            let b = at(r, off);
            let x = Y * thick + radial(q) * (thick * 0.62);
            let y = Y * thick + radial(r) * (thick * 0.62);
            let shade = V::rgb(colour);
            for (v, u) in [
                (a - x * w, w),
                (a + x * w, w),
                (b + y * end, end),
                (b + y * end, end),
                (b - y * end, end),
                (a - x * w, w),
            ] {
                m.vertex(v, dir, shade * (0.71 + 0.46 * u), GLOW);
            }
        }
    }
    m.light(tip, 3.87, 0xff6929, 2.17);
    for i in -8..8 {
        let ridge = |j: i32| {
            let u = j as f32 / 8.;
            let x = 0.70 * u;
            let v = tip + Y * x + dir * (x * 0.64) - tangent * (0.78 * x * x);
            let w = 0.125 * (1. - u.abs().powi(2));
            (v + tangent * w, v - tangent * w * 1.66, v + dir * w)
        };
        let (a, b, c) = ridge(i);
        let (u, v, w) = ridge(i + 1);
        m.quad([a, u, w, c], dir, CREAM, GLOW);
        m.quad([b, c, w, v], dir, AMBER, GLOW);
        m.quad([a, b, v, u], -dir, LEMON, GLOW);
    }
    let mut rng = Noise::seed(4015);
    for k in 0..17 {
        let time = (tick as f32 * 0.094 + 0.179 * k as f32).fract();
        let q = tip - tangent * time * 1.84 + (dir * 0.71 + Y) * rng.between(-0.39, 0.36);
        let edge = Y * 0.018 * (1. - time);
        m.tri([q - edge, q + edge, q - tangent * 0.214], dir, LEMON, GLOW);
    }
}

fn crash(m: &mut Mesh, q: V, tip: V, tick: u32, active: bool) {
    let tone = if active { RED } else { AMBER };
    let ang = tick as f32 * 0.084;
    let top = tip + Y * 1.29;
    m.taper(tip, tip + Y * 0.68, [0., 0.247], 8, LEMON, GLOW);
    m.taper(tip + Y * 0.68, top, [0.247, 0.048], 8, tone, GLOW);
    for i in 0..6 {
        let d = Z.offset(ang + TAU * i as f32 / 6.);
        let r = d.cross(Y);
        let a = tip + Y * 0.28 + d * 0.136;
        let b = top + Y * 0.19 + d * 0.476;
        let c = a.blend(b, 0.61) + d * 0.27;
        let left = c - r * 0.187;
        let right = c + r * 0.187;
        let mid = c + d * 0.068;
        let outer = b + d * 0.073;
        for (x, z, tint) in [
            (a, left, 0x9d2312),
            (left, b, 0xffbb3a),
            (b, right, 0x883e17),
            (right, a, 0xffbd5d),
        ] {
            m.tri([x, mid, z], d, tint, GOLD);
        }
        m.tri([outer, mid + r * 0.025, mid - r * 0.025], d, LEMON, GLOW);
        m.rod(a, mid, 0.016, tone, GLOW);
    }
    if active {
        m.light(tip + Y * 0.39, 4.18, 0xff852d, 3.15);
        if tip.1 < 0.41 {
            let mut rng = Noise::seed(9657);
            for i in 0..28 {
                let d = Z.offset(TAU * i as f32 / 28. + 0.053);
                let root = q + d * rng.between(0.24, 0.51);
                let end = q + d * rng.between(0.96, 2.21) + Y * rng.between(0.14, 1.52);
                let side = d.cross(Y) * rng.between(0.018, 0.128);
                m.tri([root, end - side, end + side], Y, tone, GLOW);
                m.tri(
                    [end + side, end - side, end + d * 0.176 + Y * 0.17],
                    Y,
                    LEMON,
                    GLOW,
                );
            }
        }
    }
}

fn wave(m: &mut Mesh, p: V, r: f32, radius: f32, tick: u32) {
    ring(m, p, r, 1., true);
    if r < 0.11 {
        return;
    }
    for i in 0..72 {
        let angle = TAU * i as f32 / 72.;
        let axis = Z.offset(angle);
        let side = axis.cross(Y);
        let w = (r * 0.033).min(0.195);
        let z = 0.74 + 0.26 * (angle * 13. + 0.19 * tick as f32).sin();
        let h = radius * 0.85 * z;
        let a = p + axis * r;
        let b = a + Y * h;
        let c = a - axis * h * 0.26 + Y * h * 0.39;
        let l = c - side * w;
        let u = c + side * w;
        let front = c + axis * w;
        m.tri([a, l, front], axis, RED, GLOW);
        m.tri([a, u, front], axis, AMBER, GLOW);
        m.tri([l, front, b], axis, AMBER, GLOW);
        m.tri([u, front, b], axis, LEMON, GLOW);
        m.tri([l, a, u], -axis, RED, GLOW);
        m.tri([l, u, b], -axis, AMBER, GLOW);
        let glint = b + Y * (0.07 + 0.12 * z);
        m.tri(
            [glint - side * 0.014, glint + side * 0.014, b + Y * 0.029],
            axis,
            CREAM,
            GLOW,
        );
    }
}

pub fn draw(m: &mut Mesh, h: &Hunt, tick: u32) {
    let boss = h.state().boss;
    let Some(c) = boss.cast else {
        return;
    };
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
    let radius = step.radius as f32 / 4096.;
    let t = (tick.saturating_sub(c.start) as f32 / step.windup as f32).min(1.);
    match step.kind {
        Pattern::Crash => {
            let q = units(c.mark) + Y * 0.04;
            let tip = h
                .hazard(boss, tick, [0; 3])
                .map_or(q + Y * (6.3 - t), |s| units(s.volume.at));
            ring(m, q, radius, t, tick >= onset);
            crash(m, q, tip, tick, tick >= onset);
        }
        Pattern::Sweep => sweep_arc(m, h, boss, tick, onset, reach, radius),
        Pattern::Ripple if tick < onset => ring(m, p, reach, t, false),
        Pattern::Ripple => wave(
            m,
            p,
            reach * (tick - onset) as f32 / (step.active - 1) as f32,
            radius,
            tick,
        ),
    }
}
