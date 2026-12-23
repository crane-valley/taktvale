//! Masonry stays in the terrain buffer. Only the pennant or mill sails
//! use the per-frame actor buffer.
use super::{Form, Landmark, Mesh, Paint, V, Y};
use crate::{
    math::Z,
    mesh::{CLOTH, GLOW, GOLD, STONE, WOOD},
    wind::Volume,
};
use std::f32::consts::TAU;

const OAK: u32 = 0x603529;
const BRONZE: u32 = 0xbd7934;
const BRASS: u32 = 0xffc764;
const IRON: u32 = 0x233642;
const SLATE: u32 = 0x27485a;
const TRIM: u32 = 0xffe5b6;
const PLASTER: u32 = 0xefdaa6;
const LIGHT: u32 = 0xffbc48;

impl Paint {
    fn band(self) -> u32 {
        match self {
            Self::Vermilion => 0xc23b22,
            Self::Indigo => 0x244985,
            Self::Jade => 0x107369,
            Self::Ochre => 0xe69217,
        }
    }
}

impl Landmark {
    const SAIL_RADIUS: f32 = 3.75;

    pub fn sail_half_span(&self) -> Option<V> {
        (self.form == Form::Windmill).then(|| Y.cross(self.axis()) * Self::SAIL_RADIUS)
    }

    fn axis(&self) -> V {
        Z.offset((self.yaw_degrees as f32).to_radians())
    }
    pub fn focal(&self, base: V) -> V {
        match self.form {
            Form::Lighthouse => base + Y * 9.68,
            Form::Windmill => base + Y * 6.4 + self.axis() * 1.45,
        }
    }

    pub(crate) fn sail_bounds(&self, base: V) -> Option<(V, V)> {
        if self.form != Form::Windmill {
            return None;
        }
        // The whole swept disk must be clear, including the tilted cloth and axle.
        let front = self.axis();
        let span = |side: f32, depth: f32| side.abs() * Self::SAIL_RADIUS + depth.abs() * 0.52;
        Some((
            self.focal(base),
            V(
                span(front.2, front.0),
                Self::SAIL_RADIUS,
                span(front.0, front.2),
            ),
        ))
    }

    pub fn paint_base(&self, m: &mut Mesh, p: V) {
        let paint = self.paint.band();
        let front = self.axis();
        let side = Y.cross(front);
        let high = self.form == Form::Lighthouse;
        let h = if high { 8.25 } else { 5.75 };
        let ring = |m: &mut Mesh, y: f32, z: f32, r: f32, t: f32, c, mat| {
            m.taper(p + Y * y, p + Y * z, [r, t], 16, c, mat);
        };
        ring(m, -1.25, 0.36, 1.33, 1.29, 0x655b56, STONE);
        ring(m, 0.36, 0.8, 1.3, 1.25, 0x90817a, STONE);
        ring(m, 0.8, 0.94, 1.29, 1.29, 0x5b5251, STONE);
        let r = |y: f32| 1.24 - (y - 0.94) / (h - 0.94) * 0.41;
        let mut y = 0.94;
        for (end, tint) in [
            (2.05, TRIM),
            (2.32, paint),
            (2.41, BRASS),
            (3.95, PLASTER),
            (4.98, paint),
            (h, TRIM),
        ] {
            ring(m, y, end, r(y), r(end), tint, STONE);
            y = end;
        }
        if high {
            ring(m, 6.27, 7.27, r(6.27) + 0.01, r(7.27) + 0.01, paint, STONE);
        }
        for i in 0..6 {
            let y = 1.67 + i as f32 * 1.06;
            if y >= h - 0.27 {
                break;
            }
            let axis = front.offset((i as f32 + 1.) * TAU / 4.);
            let right = Y.cross(axis);
            let center = p + Y * y + axis * r(y);
            m.box_axes(center, right * 0.45, Y * 0.76, axis * 0.13, IRON, WOOD);
            m.box_axes(
                center + axis * 0.074,
                right * 0.29,
                Y * 0.58,
                axis * 0.03,
                LIGHT,
                GLOW,
            );
            m.box_axes(
                center + axis * 0.101,
                right * 0.034,
                Y * 0.58,
                axis * 0.042,
                OAK,
                WOOD,
            );
            m.box_axes(
                center + axis * 0.101,
                right * 0.32,
                Y * 0.038,
                axis * 0.043,
                OAK,
                WOOD,
            );
            m.box_axes(
                center - Y * 0.36,
                right * 0.55,
                Y * 0.11,
                axis * 0.23,
                BRONZE,
                GOLD,
            );
        }
        let door = p + front * 1.2 + Y * 0.88;
        m.box_axes(door, side * 0.98, Y * 1.82, front * 0.24, IRON, WOOD);
        for i in -2..=2 {
            m.box_axes(
                door + front * 0.13 + side * (i as f32 * 0.155),
                side * 0.138,
                Y * 1.6,
                front * 0.066,
                if i % 2 == 0 { OAK } else { 0x845233 },
                WOOD,
            );
        }
        for d in [-0.51, 0.51] {
            m.box_axes(
                door + front * 0.17 + Y * d,
                side * 0.79,
                Y * 0.074,
                front * 0.05,
                BRONZE,
                GOLD,
            );
        }
        m.box_axes(
            door + Y * 0.96,
            side * 1.19,
            Y * 0.13,
            front * 0.66,
            SLATE,
            WOOD,
        );
        m.box_axes(
            door + front * 0.27 + Y * 0.93,
            side * 1.32,
            Y * 0.062,
            front * 0.12,
            BRASS,
            GOLD,
        );
        m.stone(
            door + front * 0.24 + side * 0.23,
            V(0.078, 0.078, 0.078),
            6,
            BRASS,
            GOLD,
        );
        ring(m, h - 0.39, h, 0.93, 1.42, OAK, WOOD);
        ring(m, h, h + 0.11, 1.45, 1.45, BRASS, GOLD);
        ring(m, h + 0.11, h + 0.24, 1.44, 1.41, IRON, WOOD);
        for i in 0..16 {
            let a = front.offset(i as f32 * TAU / 16.);
            let b = front.offset((i + 1) as f32 * TAU / 16.);
            let foot = p + a * 1.306 + Y * (h + 0.2);
            let next = p + b * 1.306 + Y * (h + 0.2);
            m.rod(foot, foot + Y * 0.76, 0.036, IRON, WOOD);
            m.rod(foot + Y * 0.76, next + Y * 0.76, 0.048, BRONZE, GOLD);
            m.rod(foot + Y * 0.29, next + Y * 0.29, 0.024, IRON, WOOD);
            if i % 2 == 0 {
                m.rod(
                    foot - Y * 0.29,
                    p + a * 0.84 + Y * (h - 0.71),
                    0.069,
                    OAK,
                    WOOD,
                );
            }
        }
        if high {
            ring(m, 8.48, 9.02, 0.93, 0.9, paint, WOOD);
            ring(m, 8.94, 9.07, 0.98, 0.98, BRONZE, GOLD);
            if self.signal.is_none() {
                ring(m, 9.07, 10.37, 0.78, 0.78, 0xffac41, GLOW);
                ring(m, 9.46, 9.94, 0.8, 0.8, 0xffe48c, GLOW);
            } else {
                ring(m, 9.07, 10.37, 0.77, 0.77, 0x243348, WOOD);
            }
            for i in 0..8 {
                let dir = front.offset(i as f32 * TAU / 8.);
                m.rod(
                    p + dir * 0.85 + Y * 9.,
                    p + dir * 0.85 + Y * 10.46,
                    0.068,
                    IRON,
                    WOOD,
                );
            }
            ring(m, 10.37, 10.53, 0.99, 1.02, OAK, WOOD);
        } else {
            ring(m, 5.96, 6.86, 0.94, 0.82, paint, WOOD);
            m.taper(
                p + Y * 6.4,
                p + Y * 6.4 + front * 1.53,
                [0.28, 0.17],
                10,
                OAK,
                WOOD,
            );
        }
        let roof = if high { 10.51 } else { 6.85 };
        for (lo, hi, r, t, material, c) in [
            (0., 0.12, 1.35, 1.38, GOLD, BRASS),
            (0.12, 0.32, 1.41, 1., WOOD, SLATE),
            (0.32, 0.84, 1., 0.52, WOOD, IRON),
            (0.84, 0.99, 0.54, 0.45, GOLD, BRONZE),
            (0.99, 1.38, 0.47, 0.1, WOOD, SLATE),
        ] {
            ring(m, roof + lo, roof + hi, r, t, c, material);
        }
        for i in 0..8 {
            let d = front.offset(i as f32 * TAU / 8.);
            m.rod(
                p + d * 1.02 + Y * (roof + 0.32),
                p + d * 0.12 + Y * (roof + 1.35),
                0.034,
                BRONZE,
                GOLD,
            );
        }
        ring(m, roof + 1.3, roof + 2.38, 0.074, 0.052, BRASS, GOLD);
        m.stone(p + Y * (roof + 2.38), V(0.1, 0.14, 0.1), 8, BRASS, GOLD);
    }
}

impl Landmark {
    pub fn animate(
        &self,
        m: &mut Mesh,
        p: V,
        tick: u32,
        progress: &taktvale_action::frontier::Progress,
        wind: &Volume,
        sparks: u16,
    ) {
        let drive = self.drive(tick, progress);
        let focus = self.focal(p);
        let band = self.paint.band();
        let front = self.axis();
        match self.form {
            Form::Lighthouse => {
                let top = p + Y * 12.78;
                let flow = wind.velocity(top);
                let horizontal = V(flow.0, 0., flow.2);
                let strength = (horizontal.length() * 0.24).min(1.);
                let dir = if strength > 0.005 {
                    horizontal.unit()
                } else {
                    front
                };
                let normal = Y.cross(dir);
                let phase = TAU * (tick % 90) as f32 / 90.;
                let strip = |k: usize| {
                    let u = k as f32 / 10.;
                    let high = top
                        + dir * (u * (0.68 + 1.14 * strength))
                        + normal * ((10. * u - phase * 2.).sin() * u * 0.32 * strength)
                        - Y * ((1. - strength) * u * u * 0.58 + 0.064 * (phase - u * 8.).sin() * u);
                    [high, high - Y * (0.53 * (1. - u * 0.88))]
                };
                for i in 0..10 {
                    let [a, b] = strip(i);
                    let [d, c] = strip(i + 1);
                    m.quad(
                        [a, b, c, d],
                        normal,
                        if i == 2 || i == 3 { TRIM } else { band },
                        CLOTH,
                    );
                }
                if drive.amount > 0. {
                    if self.signal.is_some() {
                        let lamp = |m: &mut Mesh, floor: f32, ceil: f32, radius: f32, c: u32| {
                            m.taper(p + Y * floor, p + Y * ceil, [radius, radius], 16, c, GLOW);
                        };
                        let edge = 0.65 * drive.amount;
                        lamp(m, 9.72 - edge, 9.72 + edge, 0.78, 0xffac41);
                        lamp(m, 9.72 - edge * 0.37, 9.72 + edge * 0.37, 0.8, 0xffe48c);
                    }
                    m.light(focus, 4.7, 0xffbd66, 3.8 * drive.amount);
                }
            }
            Form::Windmill => {
                let right = Y.cross(front);
                let angle = drive.angle();
                for i in 0..4 {
                    let (sin, cos) = (angle + TAU * i as f32 / 4.).sin_cos();
                    let spoke = Y * cos + right * sin;
                    let wing = right * cos - Y * sin;
                    let a = focus + spoke * 0.88;
                    let b = focus + spoke * 3.47;
                    m.box_axes(
                        focus + spoke * 1.79,
                        wing * 0.11,
                        spoke * 3.58,
                        front * 0.125,
                        OAK,
                        WOOD,
                    );
                    let edge = wing * 0.85 - front * 0.21;
                    m.quad([a, b, b + edge, a + edge * 0.56], front, TRIM, CLOTH);
                    m.rod(a + edge * 0.56, b + edge, 0.028, BRONZE, WOOD);
                    for j in 0..=5 {
                        let t = j as f32 / 5.;
                        let q = a.blend(b, t) + front * 0.015;
                        let end = q + edge * (0.56 + 0.44 * t);
                        m.rod(q, end, 0.023, BRONZE, WOOD);
                        if j == 4 {
                            let drop = spoke * 0.36;
                            m.quad(
                                [q, end, end + drop + edge * 0.061, q + drop],
                                front,
                                band,
                                CLOTH,
                            );
                        }
                    }
                }
                m.taper(
                    focus - front * 0.09,
                    focus + front * 0.23,
                    [0.29, 0.23],
                    12,
                    BRONZE,
                    GOLD,
                );
                m.taper(
                    focus + front * 0.23,
                    focus + front * 0.34,
                    [0.21, 0.085],
                    10,
                    band,
                    WOOD,
                );
            }
        }
        if let Some(age) = drive.age {
            super::signal::flare(m, focus, wind, age, sparks);
        }
    }
}
