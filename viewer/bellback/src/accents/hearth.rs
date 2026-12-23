//! Flame temperatures vary along a curved tongue. The ember shader multiplies
//! squared colour by 6.2, so using display-space reds here would clip the detail.
use super::*;
use taktvale_bellback::mesh::Puff;

pub(super) fn paint(m: &mut Mesh, wind: &Volume, f: Source, sparks: u16) {
    let seconds = f.elapsed as f32 / 60.;
    if f.kind == Trigger::Hearth
        && let Some(lamp) = m
            .lights
            .iter_mut()
            .find(|l| (l.at - (f.at + Y * (f.scale * 0.8))).length() < 0.001)
    {
        let flash = (1. - seconds * 1.28).max(0.);
        lamp.intensity *= 0.91
            + 0.054 * (seconds * 14.).sin()
            + 0.039 * (seconds * 29.).cos()
            + 0.39 * flash * flash;
    }
    let breeze = wind.velocity(f.at);
    let flow = V(breeze.0, 0., breeze.2);
    if f.kind == Trigger::Steam {
        for i in 0..16 {
            let age = (seconds + 0.097 * i as f32).rem_euclid(1.55);
            if age > seconds {
                continue;
            }
            let rise = age / 1.55;
            let drift =
                flow * (0.12 * age * age) + X * (0.132 * (age * 5. - seconds * 3.5).sin() * age);
            let size = 0.034 + rise * 0.21;
            m.puffs.push(Puff {
                center: f.at + Y * (age * 0.63) + drift,
                width: size * 1.18,
                height: size * 1.33,
                tint: V(1.41, 1.23, 1.08),
                phase: i as f32 * 1.2 + rise,
                opacity: 0.37 * (1. - rise) * (rise * 14.).min(1.),
            });
        }
        return;
    }
    let heat = (seconds * 6.3 + 0.26).min(1.);
    let mut rng = Noise::seed(0x7563_1852 ^ f.key);
    for i in 0..14 {
        let phase = i as f32 * 2.4;
        let dir = X.offset(phase);
        let side = dir.cross(Y);
        let edge = if i < 5 { 0.092 } else { 0.257 };
        let time = phase + seconds * rng.between(5.2, 9.4);
        let height = heat * (0.72 - edge + 0.16 * time.sin() + 0.145 * (time * 0.69).sin());
        let width = (0.151 + 0.048 * (time * 1.46).cos()) * (1. - edge);
        let center = |u: f32| {
            let curl = (time - 4.61 * u).sin();
            let radial = dir * (edge * (1. - 0.78 * u) + 0.117 * curl * u);
            let bend = side * (0.086 * (u * 6. - time).sin() * u) + flow * (0.11 * u * u);
            f.at + (Y * (u * height - 0.029) + radial + bend) * f.scale
        };
        let hot = if i < 5 { 0x956143 } else { 0x815020 };
        let levels = [
            (0., 0.74, 0x6a2c0e),
            (0.23, 1., hot),
            (0.47, 0.72, 0x99430f),
            (0.7, 0.469, 0x873006),
            (0.884, 0.178, 0x691404),
            (1., 0.016, 0x490b03),
        ];
        let vertex = |k: usize, n: u32| {
            let (u, r, c) = levels[k];
            let normal = X.offset(n as f32 * TAU / 6.);
            (
                center(u) + normal * (f.scale * width * r),
                normal,
                V::rgb(c),
            )
        };
        for k in 1..levels.len() {
            for j in 0..6 {
                let a = vertex(k - 1, j);
                let b = vertex(k - 1, j + 1);
                let c = vertex(k, j + 1);
                let d = vertex(k, j);
                for (p, n, v) in [a, b, c, a, c, d] {
                    m.vertex(p, n, v, EMBER);
                }
            }
        }
    }
    for i in 0..sparks {
        let span = rng.between(0.63, 1.77);
        let age = (seconds + rng.next() * span).rem_euclid(span);
        let t = age / span;
        let dir = X.offset(2.4 * i as f32);
        let drift = dir * (0.24 + 0.123 * (i as f32 + age * 4.).sin()) + flow * 0.27;
        let v = Y * rng.between(0.89, 1.8) + drift;
        let w = rng.between(0.008, 0.024) * (1. - t * t);
        if age > seconds {
            continue;
        }
        let p = f.at + (dir * 0.196 + Y * 0.24 + v * age) * f.scale;
        m.taper(p - v * 0.021, p, [0., w], 4, 0x984312, EMBER);
        m.taper(p, p + v * 0.014, [w, 0.], 4, 0xffc66b, EMBER);
    }
    for k in 0..7 {
        let u = (seconds * 0.61 + k as f32 / 7.).fract();
        if u > seconds * 0.61 {
            continue;
        }
        let drift = flow * (0.35 * u * u) + X * (0.093 * (u * 5.1 - seconds * 1.3).sin());
        let r = (0.22 + u * 0.28) * f.scale;
        m.puffs.push(Puff {
            center: f.at + (Y * (0.42 + u * 1.75) + drift) * f.scale,
            width: r,
            height: r * 1.2,
            tint: V(0.53, 0.327, 0.208),
            phase: u + 2.7 * k as f32,
            opacity: 0.14 * (1. - u),
        });
    }
}
