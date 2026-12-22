use super::*;
use crate::particles::{Source, Trigger};
use std::f32::consts::{PI, TAU};

const TIMBER: u32 = 0x683422;
const COPPER: u32 = 0xd58b3e;
const JADE: u32 = 0x145559;
const ROOF: u32 = 0x23394a;
const CREAM: u32 = 0xffdb8d;
const GRAIN: u32 = 0x9b6439;
const RED: u32 = 0xb4382b;

fn fire(m: &mut Mesh, p: V, s: f32, kind: Trigger, key: u32, ticks: u32) {
    m.sources.push(Source::fire(p, s, kind, key, ticks));
    m.firelight(p + Y * s * 0.8, s * 8.5, 0xff842c, 3.6, 0.36);
}
fn lamp(m: &mut Mesh, p: V, s: f32) {
    m.taper(
        p - Y * s * 0.32,
        p + Y * s * 0.29,
        [0.19 * s, 0.24 * s],
        8,
        0xffc065,
        18.,
    );
    for a in [-0.36, 0.28] {
        m.taper(
            p + Y * s * a,
            p + Y * s * (a + 0.08),
            [0.26 * s; 2],
            8,
            COPPER,
            GOLD,
        );
    }
    m.taper(
        p + Y * s * 0.34,
        p + Y * s * 0.63,
        [0.36 * s, 0.045 * s],
        8,
        JADE,
        16.,
    );
    for i in 0..4 {
        let d = Z.offset(i as f32 * PI / 2.);
        m.rod(
            p - Y * s * 0.31 + d * s * 0.19,
            p + Y * s * 0.31 + d * s * 0.24,
            0.019 * s,
            TIMBER,
            WOOD,
        );
    }
    m.firelight(p, 4.4 * s, 0xffaa45, 2.6, 0.11);
}
pub(crate) fn banner(m: &mut Mesh, p: V, dir: V, s: f32) {
    let right = dir.cross(Y);
    m.taper(
        p - Y * 0.57,
        p + Y * s * 4.25,
        [s * 0.10, s * 0.052],
        7,
        TIMBER,
        WOOD,
    );
    let top = p + Y * s * 3.93;
    m.rod(
        top - dir * s * 0.21,
        top + dir * s * 1.16,
        0.049 * s,
        COPPER,
        GOLD,
    );
    for i in 0..9 {
        let point = |i: i32, v: f32| {
            let u = i as f32 / 9.;
            top + dir * s * (0.19 + v * 0.81 + u * 0.36)
                + right * s * (0.04 + (u * 4.3 + v * 1.6).sin() * u * 0.11)
                - Y * s * u * (2.16 - (1. - (v - 0.5).abs() * 2.) * 0.42)
        };
        for (a, b, c) in [
            (0., 0.09, COPPER),
            (0.09, 0.5, RED),
            (0.5, 0.91, RED),
            (0.91, 1., COPPER),
        ] {
            let tint = if i == 1 || i == 5 { CREAM } else { c };
            for (k, w) in [(i, a), (i, b), (i + 1, b), (i, a), (i + 1, b), (i + 1, a)] {
                // The upper edge stays fixed. The fractional tag supplies the wind weight.
                m.vertex(point(k, w), right, V::rgb(tint), 32. + k as f32 / 18.);
            }
        }
    }
    m.taper(
        top + Y * s * 0.27,
        top + Y * s * 0.71,
        [0.12 * s, 0.],
        6,
        CREAM,
        GOLD,
    );
}
fn hut(m: &mut Mesh, p: V, forge: bool, tick: u32) {
    let tone = if forge { RED } else { JADE };
    let size = if forge { 1.75 } else { 2.31 };
    let top = p + Y * 2.69;
    m.block(p - Y * 0.38, V(size * 2. + 0.5, 0.89, 2.85), 0x817260, 14.);
    for i in 0..12 {
        m.block(
            p + Z * (i as f32 * 0.226 - 1.24) + Y * 0.091,
            V(2. * size + 0.31, 0.083, 0.21),
            if i % 3 == 1 { GRAIN } else { 0x854928 },
            WOOD,
        );
    }
    for x in [-size, size] {
        for z in [-1., 1.] {
            let q = p + X * x + Z * z;
            m.block(q + Y * 1.36, V(0.18, 2.82, 0.18), TIMBER, WOOD);
            m.taper(q, q + Y * 0.4, [0.29, 0.21], 6, 0x534850, STONE);
            for h in [0.44, 2.24, 2.51] {
                m.block(q + Y * h, V(0.22, 0.088, 0.22), COPPER, GOLD);
            }
            m.rod(
                q + Y * 2.,
                q + Y * 2.67 - X * x.signum() * 0.68,
                0.073,
                TIMBER,
                WOOD,
            );
        }
        let end = top + X * x;
        m.block(end, V(0.2, 0.21, 3.1), GRAIN, WOOD);
        for d in [-1., 1.] {
            m.rod(end + Z * d * 1.3, end + Y * 1.29, 0.083, CREAM, WOOD);
        }
        let peg = end + Z * 1.31;
        m.rod(peg, peg - Y * 0.54, 0.018, COPPER, GOLD);
        lamp(m, peg - Y * 0.76, 1.05);
    }
    for k in [-1., 1.] {
        let ridge = top + Y * 1.36;
        let eave = top + Z * k * 1.79 - Y * 0.08;
        let slope = eave - ridge;
        let normal = X.cross(slope).unit() * k;
        for i in 0..8 {
            let q = ridge
                + slope * ((i as f32 + 0.5) / 8.)
                + normal * (0.076 * (i as f32 / 7.).powi(3));
            m.box_axes(
                q,
                X * (2. * size + 1.37),
                normal * 0.13,
                slope * 0.16,
                if i % 3 == 2 { ROOF } else { tone },
                CLOTH,
            );
            for x in [-size - 0.71, size + 0.71] {
                m.box_axes(
                    q + X * x,
                    V(0.12, 0., 0.),
                    normal * 0.2,
                    slope * 0.135,
                    COPPER,
                    GOLD,
                );
            }
        }
        m.block(eave, V(size * 2. + 1.64, 0.14, 0.15), GRAIN, WOOD);
        m.block(
            eave + Y * 0.13,
            V(size * 2. + 1.64, 0.056, 0.193),
            CREAM,
            GOLD,
        );
    }
    m.rod(
        top + Y * 1.44 - X * (size + 0.82),
        top + Y * 1.44 + X * (size + 0.82),
        0.105,
        COPPER,
        GOLD,
    );
    m.block(
        p + Y * 1.22 - Z * 1.15,
        V(size * 2., 2.2, 0.12),
        tone,
        CLOTH,
    );
    for x in [-0.73, 0., 0.73] {
        m.block(
            p + X * x + Y * 1.42 - Z * 1.05,
            V(0.075, 2.49, 0.1),
            GRAIN,
            WOOD,
        );
    }
    if forge {
        let q = p - X * 0.71;
        m.taper(q, q + Y * 1.26, [0.85, 0.69], 10, 0x55464a, STONE);
        m.taper(q + Y * 1.24, q + Y * 1.42, [0.82; 2], 10, COPPER, 16.);
        fire(m, q + Y * 1.41, 0.69, Trigger::Forge, 1, tick + 240);
        let b = p + X * 0.68 + Z * 0.73;
        m.taper(b, b + Y * 0.78, [0.39, 0.30], 9, TIMBER, WOOD);
        m.block(b + Y * 0.87, V(0.91, 0.25, 0.47), 0x3f4a55, 19.);
        m.taper(
            b + Y * 0.91 - X * 0.37,
            b + Y * 0.94 - X * 0.82,
            [0.15, 0.],
            7,
            0x9aadba,
            19.,
        );
    } else {
        for i in 0..4 {
            let q = p + X * (i as f32 * 0.95 - 1.4);
            m.block(
                q + Y * 0.24,
                V(0.84, 0.27, 1.84),
                if i % 2 == 0 { RED } else { 0x266e79 },
                CLOTH,
            );
            m.block(q + Y * 0.41 - Z * 0.61, V(0.71, 0.16, 0.42), CREAM, CLOTH);
        }
    }
}

fn fireplace(m: &mut Mesh, p: V, age: Option<u32>) {
    for i in 0..11 {
        let d = Z.offset(i as f32 * TAU / 11.);
        m.stone(p + d * 0.59, V(0.212, 0.26, 0.2), 5, 0x584250, 14.);
    }
    for i in 0..4 {
        let d = X.offset(i as f32 * 1.52);
        let a = p + d * 0.51 + Y * 0.12;
        let b = p - d * 0.12 + Y * 0.41;
        m.rod(a, b, 0.106, 0x49262a, WOOD);
        m.rod(a, a + (a - b).unit() * 0.012, 0.084, GRAIN, WOOD);
        if age.is_some() {
            let side = d.cross(Y);
            for stripe in [-0.041, 0.019, 0.072] {
                let rim = side * stripe + Y * (0.116 - 0.66 * stripe * stripe);
                m.rod(a.blend(b, 0.23) + rim, b + rim, 0.009, 0xff4b0c, GLOW);
            }
        }
    }
    let Some(age) = age else {
        return;
    };
    fire(m, p + Y * 0.25, 1.16, Trigger::Hearth, 2, age);
    for d in [-1., 1.] {
        m.rod(
            p + X * d * 0.98,
            p + Y * 2.28 + X * d * 0.68,
            0.061,
            TIMBER,
            WOOD,
        );
    }
    m.rod(p - X + Y * 2.08, p + X + Y * 2.08, 0.044, TIMBER, WOOD);
    let rim = p + Y * 1.58;
    for (bottom, top, r1, r2, tint) in [
        (1.14, 1.24, 0.18, 0.33, 0x282d42),
        (1.24, 1.41, 0.33, 0.413, 0x2a3a4c),
        (1.41, 1.54, 0.413, 0.38, 0x35455a),
        (1.54, 1.58, 0.404, 0.404, COPPER),
        (1.59, 1.62, 0.428, 0.411, 0x8a4731),
        (1.62, 1.7, 0.411, 0.175, 0xb56432),
        (1.7, 1.75, 0.071, 0.054, 0x442532),
        (1.75, 1.8, 0.101, 0.074, 0xd4863e),
    ] {
        m.taper(
            p + Y * bottom,
            p + Y * top,
            [r1, r2],
            16,
            tint,
            if tint == COPPER { GOLD } else { 19. },
        );
    }
    for i in 0..12 {
        let out = Z.offset(i as f32 * TAU / 12.);
        m.rod(
            rim + out * 0.397 - Y * 0.16,
            rim + out * 0.429 - Y * 0.16,
            0.02,
            COPPER,
            GOLD,
        );
    }
    for sign in [-1., 1.] {
        let hook = rim + X * (sign * 0.405) - Y * 0.094;
        m.rod(hook, p + Y * 1.965, 0.019, 0x52352e, 19.);
        m.rod(hook - X * 0.05, hook + X * 0.05, 0.06, COPPER, 16.);
        let l = p + Y * 2.08 + X * (sign * 0.04);
        m.rod(l, p + Y * 1.954, 0.024, 0x52352e, 19.);
    }
    if let Some(elapsed) = age.checked_sub(39) {
        m.sources.push(Source::fire(
            rim + X * 0.31 + Y * 0.062,
            1.,
            Trigger::Steam,
            11,
            elapsed,
        ));
    }
}

fn resource(m: &mut Mesh, p: V, k: Kind, ready: bool) {
    let base = p + Y * 0.09;
    if !ready {
        m.stone(base, V(0.42, 0.17, 0.45), 6, 0x705348, STONE);
        return;
    }
    if k == Kind::Berries {
        for i in 0..11 {
            let d = Z.offset(i as f32 * 2.4);
            let q = p + d * 0.49 + Y * (0.62 + 0.24 * (i as f32 * 0.7).sin());
            m.rod(p, q, 0.042, GRAIN, WOOD);
            m.stone(q, V(0.37, 0.31, 0.36), 5, 0x43924c, 11.);
            m.stone(
                q + d * 0.26 + Y * 0.18,
                V(0.115, 0.13, 0.13),
                6,
                0xf44135,
                22.,
            );
        }
    } else if k == Kind::Timber {
        for (x, h) in [(-0.242, 0.12), (0.21, 0.16), (-0.028, 0.52)] {
            let q = base + X * x + Y * h;
            m.rod(q + Z * 0.79, q - Z * 0.79, 0.236, TIMBER, WOOD);
            m.rod(q + Z * 0.8, q - Z * 0.8, 0.179, 0xe9ac63, WOOD);
            for d in [-0.29, 0.29] {
                m.rod(
                    q + Z * (d - 0.045),
                    q + Z * (d + 0.046),
                    0.245,
                    COPPER,
                    WOOD,
                );
            }
        }
    } else {
        m.stone(base, V(0.87, 0.65, 0.64), 7, 0x59637c, STONE);
        for i in 0..6 {
            let d = Z.offset(i as f32 * 2.4);
            let q = base + Y * 0.2 + d * 0.2;
            let end = q + Y * (0.55 + (i % 3) as f32 * 0.18) + d * 0.37;
            m.taper(q, end, [0.179, 0.113], 5, 0x48aea6, 21.);
            m.taper(end, end + Y * 0.14, [0.114, 0.], 5, 0x91ffef, 21.);
        }
    }
}
fn beacon(m: &mut Mesh, p: V, on: bool, t: f32) {
    for i in 0..3 {
        let size = 1.52 - 0.28 * i as f32;
        m.block(
            p + Y * (i as f32 * 0.159),
            V(size, 0.18, size),
            0x88533c,
            STONE,
        );
    }
    let pole = p + Y * 0.42;
    m.taper(pole, pole + Y * 2.4, [0.32, 0.19], 8, JADE, 16.);
    for h in [0.12, 1.92, 2.1, 2.44] {
        m.taper(
            pole + Y * h,
            pole + Y * (h + 0.11),
            [0.39; 2],
            8,
            0xe9ac49,
            GOLD,
        );
    }
    let core = pole + Y * 3.48;
    for j in 0..3 {
        let d = Z.offset(j as f32 * PI / 3. + 0.21 * t);
        for r in [1.06, 1.12] {
            m.halo(core, d, Y, r, COPPER, 16.);
        }
    }
    let c = if on { 0xffde7f } else { 0x28bdba };
    for sign in [-1., 1.] {
        m.taper(
            core,
            core + Y * sign * 0.71,
            [0.364, 0.],
            7,
            c,
            if on { GLOW } else { 21. },
        );
    }
    if on {
        m.light(core, 10., 0xffb446, 4.8);
        for i in 0..9 {
            let a = (t * 0.43 + i as f32 * 0.21).fract();
            let d = Z.offset(TAU * a + i as f32) * a;
            m.taper(
                core + d + Y * a * 10.,
                core + d + Y * (a * 10. + 0.31),
                [0.049, 0.],
                5,
                CREAM,
                GLOW,
            );
        }
        m.taper(core, core + Y * 100., [0.14, 0.042], 7, 0xff8d32, GLOW);
    }
}
fn court(m: &mut Mesh, p: V, age: u32, active: bool) {
    for i in 0..4 {
        let f = Z.offset(i as f32 * PI * 0.5);
        let side = f.cross(Y);
        let at = p + f * 15.17;
        for k in [-1., 1.] {
            let base = at + side * k * 9.;
            m.taper(
                base - Y * 0.26,
                base + Y * 2.68,
                [0.52, 0.35],
                8,
                0x795842,
                14.,
            );
            m.taper(
                base + Y * 2.49,
                base + Y * 2.83,
                [0.48, 0.71],
                8,
                COPPER,
                16.,
            );
            if active {
                let key = 3 + i * 2 + u32::from(k > 0.);
                fire(m, base + Y * 2.86, 0.96, Trigger::Brazier, key, age);
            }
            banner(m, at + side * k * 13.81, -side * k, 1.56);
            if active {
                for h in [0.31, 0.77] {
                    m.rod(
                        base + Y * h,
                        at + side * k * 14.98 + Y * h,
                        0.087,
                        RED,
                        WOOD,
                    );
                }
            }
        }
        if active {
            for j in 0..13 {
                m.box_axes(
                    at + side * ((j as f32 - 6.) * 1.39),
                    side * 1.35,
                    Y * 0.24,
                    f * 0.21,
                    0x6c4738,
                    WOOD,
                );
            }
        }
    }
    for i in 0..32 {
        let d = Z.offset(TAU * i as f32 / 32.);
        let r = d.cross(Y);
        let q = p + Y * 0.018 + d * 10.;
        let n = if i % 4 == 0 { 2.1 } else { 0.68 };
        m.tri([q - r * 0.44, q + r * 0.44, q + d * n], Y, 0xb68c49, PATH);
        m.tri([q - r * 0.44, q + r * 0.44, q - d * n], Y, 0x825a40, PATH);
    }
    for r in [4., 4.08, 9.44, 10.64, 12.42] {
        m.halo(p + Y * 0.015, X, Z, r, 0x9e7240, PATH);
    }
}
impl Trip<'_> {
    pub(super) fn sites(&self, m: &mut Mesh, focus: V, markers: bool) {
        self.place_sites(m, focus, markers, |m, p| resource(m, p, Kind::Timber, true));
    }

    pub(super) fn place_sites(
        &self,
        m: &mut Mesh,
        focus: V,
        markers: bool,
        logs: fn(&mut Mesh, V),
    ) {
        let g = self.game();
        let time = self.at() as f32 / 60.;
        let camp = g.state().camp;
        for (i, s) in g.mission().land.sites.iter().enumerate() {
            let p = self.chart.cell(s.at);
            let d = (focus - p).length();
            if d > 68. {
                continue;
            }
            match s.kind {
                Kind::Forge => {
                    hut(m, p - Z * 2.15, true, self.at());
                    m.taper(p, p + Y * 0.57, [0.35, 0.26], 8, TIMBER, WOOD);
                    if camp.gear {
                        m.taper(p + Y * 0.5, p + Y * 0.63, [0.37, 0.24], 8, COPPER, 16.);
                    }
                }
                Kind::Hearth => {
                    let age = g
                        .state()
                        .progress
                        .fire
                        .map(|tick| self.at().saturating_sub(tick + 1));
                    fireplace(m, p, age);
                    if camp.fire {
                        hut(m, self.on_ground(p - Z * 3.27), false, self.at());
                        banner(m, self.on_ground(p + X * 2.69), X, 1.);
                    }
                }
                Kind::Post => banner(m, p, X, 1.2),
                Kind::Beacon => beacon(m, p, camp.delivered, time),
                Kind::Den => court(m, p, g.hunt().state().tick, self.fighting()),
                Kind::Timber if d < 14. && g.state().renew[i] <= g.wildlife().tick() => logs(m, p),
                kind => resource(m, p, kind, g.state().renew[i] <= g.wildlife().tick()),
            }
            if !self.fighting() && markers && Some(i) == g.next_site(self.slot) && d < 30. {
                m.halo(p + Y * 0.085, X, Z, 1.63, 0xffda61, WIRE);
            }
        }
        if !self.fighting()
            && markers
            && let Some(p) = g.next_point(self.slot)
        {
            let at = self.chart.feet(p);
            if (at - focus).length() < 39. {
                let q = at + Y * (2.74 + (time * 2.5).sin() * 0.108);
                for s in [-1., 1.] {
                    m.taper(q, q + Y * 0.25 * s, [0.133, 0.], 4, 0xffd457, WIRE);
                }
            }
        }
    }
    fn on_ground(&self, p: V) -> V {
        V(p.0, self.chart.ground(p.0, p.2), p.2)
    }
}
