use super::land::Chart;
use crate::{
    actors::{Walker, traveller},
    math::*,
    mesh::*,
};
use std::f32::consts::{PI, TAU};
use taktvale_action::wilds::{Kind, Motion, feed::Actor};

const CREAM: u32 = 0xffe6bd;
const DARK: u32 = 0x36221f;
const BLACK: u32 = 0x170f13;

struct Pose {
    base: V,
    forward: V,
    side: V,
    phase: f32,
    stride: f32,
    bounce: f32,
    detailed: bool,
    coat: u32,
}
impl Pose {
    fn p(&self, x: f32, y: f32, z: f32) -> V {
        self.base + self.forward * x + Y * y + self.side * z
    }
    fn shape(&self, m: &mut Mesh, centre: V, radii: V, t: f32, c: u32) {
        let (sine, cos) = t.sin_cos();
        let a = self.forward * cos + Y * sine;
        let b = Y * cos - self.forward * sine;
        let tint = V::rgb(c);
        let (n, k) = if self.detailed { (9, 6) } else { (5, 3) };
        let unit = |i: usize, j: usize| {
            let (s, t) = (TAU * (i % n) as f32 / n as f32).sin_cos();
            let (v, r) = (PI * (j as f32 / k as f32 - 0.5)).sin_cos();
            let p =
                centre + a * (radii.0 * r * t) + b * (radii.1 * v) + self.side * (radii.2 * r * s);
            let normal =
                (a * (r * t / radii.0) + b * (v / radii.1) + self.side * (r * s / radii.2)).unit();
            (p, normal, tint * (0.91 + 0.088 * v))
        };
        let mut strip = [(V::default(), V::default(), V::default()); 9];
        for j in 0..=k {
            let mut next = strip;
            for (i, value) in next.iter_mut().enumerate().take(n) {
                *value = unit(i, j);
            }
            if j > 0 {
                let mut emit = |(p, v, c)| m.vertex(p, v, c, 22.);
                for i in 0..n {
                    let u = (i + 1) % n;
                    if j > 1 {
                        emit(strip[i]);
                        emit(strip[u]);
                        emit(next[i]);
                    }
                    if j < k {
                        emit(next[i]);
                        emit(strip[u]);
                        emit(next[u]);
                    }
                }
            }
            strip = next;
        }
    }
    fn coat(&self, m: &mut Mesh, sections: &[(V, f32, f32, u32)]) {
        let n = if self.detailed { 10 } else { 6 };
        let mut prev = [(V::default(), V::default(), V::default()); 10];
        for (j, &(at, width, depth, colour)) in sections.iter().enumerate() {
            let axis = (sections[(j + 1).min(sections.len() - 1)].0
                - sections[j.saturating_sub(1)].0)
                .unit();
            let normal = axis.cross(self.side).unit();
            let lateral = normal.cross(axis).unit();
            let mut ring = prev;
            for (i, v) in ring.iter_mut().enumerate().take(n) {
                let (x, y) = (TAU * i as f32 / n as f32).sin_cos();
                let pt = at + lateral * x * width + normal * y * depth;
                *v = (
                    pt,
                    (lateral * x + normal * y).unit(),
                    V::rgb(colour) * (1. + 0.064 * y),
                );
            }
            if j > 0 {
                for i in 0..n {
                    let k = (i + 1) % n;
                    for (p, v, c) in [prev[i], prev[k], ring[k], prev[i], ring[k], ring[i]] {
                        m.vertex(p, v, c, 22.);
                    }
                }
            }
            prev = ring;
        }
    }
    fn leg(&self, m: &mut Mesh, chart: Chart, hip: V, side: f32, front: bool, r: f32) {
        let dir = if front { 1. } else { -1. };
        let q = self.phase + if dir * side > 0. { 0. } else { PI };
        let mut hoof = hip + self.forward * (self.stride * q.sin());
        hoof.1 = chart.ground(hoof.0, hoof.2) + 0.065 + q.cos().max(0.) * self.stride * 0.68;
        let shin = hoof + Y * 0.16 - self.forward * r * 0.54;
        let hock = shin.blend(hip, 0.39) - self.forward * r * (if front { 0.28 } else { 1.67 });
        let knee = hip.blend(hock, 0.66) + self.forward * r * (if front { -0.44 } else { 1.33 });
        self.coat(
            m,
            &[
                (hip + Y * 0.046, r * 0.84, r * 1.4, self.coat),
                (hip.blend(knee, 0.48), r * 1.01, r * 1.34, self.coat),
                (knee, r * 0.69, r * 0.82, self.coat),
                (hock.blend(knee, 0.33), r * 0.56, r * 0.63, 0xae6031),
                (hock, r * 0.63, r * 0.58, 0x61382c),
                (shin.blend(hock, 0.29), r * 0.34, r * 0.42, DARK),
                (shin, r * 0.45, r * 0.49, 0x422b25),
                (hoof, r * 0.46, r * 0.48, 0x9a6543),
            ],
        );
        self.shape(
            m,
            hoof + self.forward * 0.023,
            V(r * 0.87, 0.066, r * 0.57),
            -0.25,
            BLACK,
        );
    }
    fn eye(&self, m: &mut Mesh, at: V, side: f32, r: f32) {
        self.shape(m, at, V(r * 1.4, r, r * 0.76), 0.18, BLACK);
        if self.detailed {
            self.shape(
                m,
                at + (self.side * side * 0.74 + Y * 0.41 + self.forward * 0.3) * r,
                V(0.007, 0.007, 0.007),
                0.,
                0xfff7da,
            );
        }
    }
    fn antler(&self, m: &mut Mesh, at: V, s: f32) {
        let nodes = [
            (0., 0., 0., 0.044),
            (-0.02, 0.12, 0.09, 0.043),
            (-0.123, 0.24, 0.27, 0.036),
            (-0.27, 0.46, 0.37, 0.029),
            (-0.34, 0.68, 0.42, 0.019),
            (-0.27, 0.84, 0.40, 0.),
        ];
        let p = |i: usize| {
            let (x, y, z, _) = nodes[i];
            at + self.forward * x + Y * y + self.side * z * s
        };
        for i in 0..5 {
            let c = if i < 2 { 0x905337 } else { 0xe0b176 };
            m.taper(p(i), p(i + 1), [nodes[i].3, nodes[i + 1].3], 6, c, 22.);
            if i > 0 {
                let a = p(i)
                    + Y * 0.11
                    + self.forward * (0.19 - i as f32 * 0.015)
                    + self.side * s * 0.05;
                let tip =
                    a + Y * (0.092 + 0.026 * i as f32) + self.forward * (0.08 - i as f32 * 0.031);
                m.taper(p(i), a, [0.027, 0.017], 5, c, 22.);
                m.taper(a, tip, [0.018, 0.], 5, 0xffdca6, 22.);
            }
        }
    }
    fn hart(&self, m: &mut Mesh, c: Chart) {
        let b = self.bounce;
        let amber = self.coat;
        let idle = if self.stride == 0. {
            (self.phase * 0.64).sin().max(0.).powi(3)
        } else {
            0.
        };
        let head = self.p(0.72 + 0.35 * idle, 1.62 + b - 0.60 * idle, 0.);
        let chest = self.p(0.32, 1.05 + b, 0.);
        self.shape(
            m,
            self.p(0., 1.05 + b, 0.),
            V(0.79, 0.329, 0.278),
            -0.04,
            amber,
        );
        self.shape(
            m,
            self.p(-0.06, 0.905 + b, 0.),
            V(0.54, 0.216, 0.235),
            -0.065,
            0xe8c293,
        );
        self.shape(
            m,
            self.p(-0.49, 1.064 + b, 0.),
            V(0.316, 0.36, 0.264),
            0.,
            amber,
        );
        self.shape(
            m,
            self.p(-0.761, 1.23 + b, 0.),
            V(0.183, 0.072, 0.083),
            0.68,
            CREAM,
        );
        self.shape(m, chest, V(0.342, 0.336, 0.271), 0.41, amber);
        self.coat(
            m,
            &[
                (chest - Y * 0.11, 0.215, 0.198, amber),
                (chest.blend(head, 0.22), 0.242, 0.293, amber),
                (chest.blend(head, 0.48), 0.194, 0.201, amber),
                (chest.blend(head, 0.78), 0.143, 0.153, amber),
                (head, 0.122, 0.127, amber),
            ],
        );
        let throat = chest.blend(head, 0.52) + self.forward * 0.146 - Y * 0.099;
        self.shape(
            m,
            throat,
            V(0.239, 0.051, 0.115),
            0.93 - idle * 0.9,
            0xfed49f,
        );
        let snout = head + self.forward * 0.217 - Y * (0.063 + 0.079 * idle);
        self.shape(m, head, V(0.239, 0.19, 0.157), -0.14, amber);
        self.shape(
            m,
            snout,
            V(0.211, 0.104, 0.116),
            -0.4 - idle * 0.15,
            0xd59255,
        );
        self.shape(m, snout - Y * 0.078, V(0.143, 0.054, 0.094), -0.38, CREAM);
        self.shape(
            m,
            snout + self.forward * 0.172 - Y * 0.043,
            V(0.065, 0.065, 0.091),
            0.,
            DARK,
        );
        for side in [-1., 1.] {
            let right = self.side * side;
            let eye = head + right * 0.143 + self.forward * 0.094 + Y * 0.038;
            self.shape(
                m,
                eye + Y * 0.022 - right * 0.009,
                V(0.068, 0.035, 0.022),
                0.05,
                0xe5a661,
            );
            self.eye(m, eye + right * 0.008, side, 0.033);
            let ear = head + right * 0.199 + Y * 0.131 - self.forward * 0.108;
            self.shape(m, ear, V(0.133, 0.061, 0.094), -0.76, amber);
            self.shape(
                m,
                ear + self.forward * 0.04 + Y * 0.038,
                V(0.101, 0.016, 0.069),
                -0.76,
                CREAM,
            );
            self.antler(m, head + right * 0.082 + Y * 0.11, side);
            self.leg(
                m,
                c,
                self.p(0.38, 1.07 + b, 0.157 * side),
                side,
                true,
                0.104,
            );
            self.leg(
                m,
                c,
                self.p(-0.473, 1.09 + b, 0.152 * side),
                side,
                false,
                0.123,
            );
            if self.detailed {
                for i in 0..7 {
                    let x = i as f32 * 0.097 - 0.337;
                    let y = 0.119 + 0.041 * (i % 2) as f32;
                    let z = 0.279
                        * (1. - (x / 0.79).powi(2) - ((y + x * 0.04) / 0.329).powi(2))
                            .max(0.)
                            .sqrt();
                    self.shape(
                        m,
                        self.p(x, 1.05 + y + b, z * side),
                        V(0.038, 0.018, 0.009),
                        0.13,
                        0xffdf9e,
                    );
                }
            }
        }
    }
    fn boar(&self, m: &mut Mesh, c: Chart) {
        let b = self.bounce;
        let head = self.p(0.55, 0.604 + b, 0.);
        self.shape(
            m,
            self.p(-0.031, 0.626 + b, 0.),
            V(0.738, 0.406, 0.382),
            0.076,
            self.coat,
        );
        self.shape(m, head, V(0.393, 0.327, 0.308), -0.52, 0x66413a);
        self.shape(
            m,
            head + self.forward * 0.296 - Y * 0.16,
            V(0.245, 0.146, 0.174),
            -0.45,
            0x965349,
        );
        self.shape(
            m,
            head + self.forward * 0.492 - Y * 0.21,
            V(0.076, 0.109, 0.157),
            -0.19,
            0xb4705e,
        );
        for i in 0..15 {
            let u = i as f32 / 15.;
            let x = u - 0.482;
            let p = self.p(x, 0.98 + b - 0.34 * x * x, 0.);
            m.taper(
                p - Y * 0.067,
                p - self.forward * 0.132 + Y * (0.051 + 0.194 * u),
                [0.124, 0.],
                5,
                DARK,
                22.,
            );
        }
        for side in [-1., 1.] {
            let u = self.side * side;
            self.eye(
                m,
                head + u * 0.257 + self.forward * 0.172 + Y * 0.071,
                side,
                0.036,
            );
            self.shape(
                m,
                head + self.forward * 0.556 + u * 0.069 - Y * 0.201,
                V(0.016, 0.034, 0.022),
                0.,
                BLACK,
            );
            let ear = head + u * 0.169 + Y * 0.204;
            m.taper(
                ear,
                ear + u * 0.14 + Y * 0.22 - self.forward * 0.12,
                [0.112, 0.],
                5,
                DARK,
                22.,
            );
            let tusk = head + self.forward * 0.252 + u * 0.125 - Y * 0.223;
            let mid = tusk + self.forward * 0.13 + u * 0.135;
            m.taper(tusk, mid, [0.044, 0.034], 6, CREAM, 22.);
            m.taper(
                mid,
                mid + u * 0.045 + Y * 0.17 - self.forward * 0.019,
                [0.034, 0.],
                6,
                CREAM,
                22.,
            );
            self.leg(
                m,
                c,
                self.p(0.364, 0.65 + b, side * 0.212),
                side,
                true,
                0.121,
            );
            self.leg(
                m,
                c,
                self.p(-0.424, 0.629 + b, side * 0.206),
                side,
                false,
                0.137,
            );
        }
    }
    fn hare(&self, m: &mut Mesh) {
        let b = self.bounce
            + if self.stride > 0. {
                self.phase.sin().max(0.) * 0.118
            } else {
                0.
            };
        let head = self.p(0.19, 0.348 + b, 0.);
        self.shape(
            m,
            self.p(0., 0.223 + b, 0.),
            V(0.252, 0.173, 0.146),
            0.28,
            self.coat,
        );
        self.shape(
            m,
            self.p(-0.256, 0.213 + b, 0.),
            V(0.084, 0.081, 0.079),
            0.,
            CREAM,
        );
        self.shape(m, head, V(0.138, 0.125, 0.117), 0., self.coat);
        self.shape(
            m,
            head + self.forward * 0.107 - Y * 0.042,
            V(0.07, 0.065, 0.077),
            0.,
            CREAM,
        );
        self.shape(
            m,
            head + self.forward * 0.17 - Y * 0.016,
            V(0.014, 0.019, 0.021),
            0.,
            DARK,
        );
        for side in [-1., 1.] {
            let u = self.side * side;
            self.eye(
                m,
                head + u * 0.099 + self.forward * 0.061 + Y * 0.024,
                side,
                0.019,
            );
            let a = 1.99 + 0.065 * (self.phase + side).sin() + self.stride * 1.1;
            let ear = head + u * 0.074 + self.forward * a.cos() * 0.175 + Y * (a.sin() * 0.187);
            self.shape(m, ear, V(0.182, 0.044, 0.048), a, DARK);
            self.shape(
                m,
                ear + self.forward * 0.035,
                V(0.135, 0.017, 0.036),
                a,
                0xe6a899,
            );
            self.shape(
                m,
                self.p(-0.118, 0.16 + b, 0.087 * side),
                V(0.14, 0.103, 0.074),
                0.61,
                self.coat,
            );
            for x in [-0.106, 0.142] {
                self.shape(
                    m,
                    self.p(x, 0.053 + b, 0.092 * side),
                    V(0.103, 0.055, 0.045),
                    0.,
                    CREAM,
                );
            }
        }
    }
}

fn distant(m: &mut Mesh, p: &Pose, species: Kind) {
    let (h, l, w) = match species {
        Kind::Hart => (1.06, 0.78, 0.295),
        Kind::Boar => (0.61, 0.73, 0.371),
        _ => (0.24, 0.23, 0.141),
    };
    p.shape(m, p.p(0., h + p.bounce, 0.), V(l, w, w), 0., p.coat);
    let neck = p.p(l, h * 1.4 + p.bounce, 0.);
    m.taper(
        p.p(l * 0.43, h, 0.),
        neck,
        [w * 0.9, w * 0.57],
        5,
        p.coat,
        22.,
    );
    p.shape(
        m,
        neck + p.forward * w * 0.38,
        V(w, w * 0.62, w * 0.48),
        -0.22,
        p.coat,
    );
    for side in [-1., 1.] {
        for end in [-1., 1.] {
            let x = l * 0.61 * end;
            m.taper(
                p.p(x, h, side * w * 0.5),
                p.p(
                    x + end * side * p.stride * p.phase.sin(),
                    0.03,
                    side * w * 0.61,
                ),
                [w * 0.32, w * 0.14],
                4,
                DARK,
                22.,
            );
        }
        if species == Kind::Hart {
            m.taper(
                neck,
                neck + p.side * side * 0.41 + Y * 0.64 - p.forward * 0.18,
                [0.054, 0.],
                4,
                CREAM,
                22.,
            );
        }
    }
}

pub(crate) fn populate(
    m: &mut Mesh,
    chart: Chart,
    actors: &[Actor],
    eye: V,
    seconds: f32,
    observer: u64,
) {
    populate_with(m, chart, actors, eye, seconds, observer, |mesh, _, pose| {
        traveller(mesh, pose)
    });
}

pub(crate) fn populate_with(
    m: &mut Mesh,
    chart: Chart,
    actors: &[Actor],
    eye: V,
    seconds: f32,
    observer: u64,
    mut visit: impl FnMut(&mut Mesh, u64, &Walker),
) {
    let mut near = actors
        .iter()
        .map(|&a| {
            let at = chart.feet(a.at);
            ((at - eye).length(), at, a)
        })
        .collect::<Vec<_>>();
    near.sort_unstable_by(|a, b| {
        let first = |p: &(f32, V, Actor)| p.2.body.id != observer;
        first(a)
            .cmp(&first(b))
            .then(a.0.total_cmp(&b.0))
            .then(a.2.body.id.cmp(&b.2.body.id))
    });
    let mut players = 0;
    let mut beasts = 0;
    for (dist, at, a) in near {
        let detailed = if a.body.kind == Kind::Traveller {
            players += 1;
            players <= 8
        } else {
            beasts += 1;
            beasts <= 32
        };
        draw(m, chart, a, at, seconds, (dist, detailed), &mut visit);
    }
}
fn draw(
    m: &mut Mesh,
    chart: Chart,
    a: Actor,
    at: V,
    seconds: f32,
    (dist, detailed): (f32, bool),
    visit: &mut impl FnMut(&mut Mesh, u64, &Walker),
) {
    let [x, z] = a.body.heading;
    let front = V(x as f32, 0., z as f32).unit();
    let moving = a.body.motion != Motion::Rest;
    let run = a.body.motion == Motion::Flee;
    if a.body.kind == Kind::Traveller {
        let palette = if chart.land.is_some() {
            crate::battle::models::COATS
        } else {
            [0xa83228, 0x14758b, 0x73469b, 0x298157]
        };
        let cloak = palette[(a.body.id as usize - 1) % 4];
        if !detailed {
            m.taper(
                at + Y * 0.23,
                at + Y * 1.32,
                [0.385, 0.243],
                9,
                cloak,
                CLOTH,
            );
            for sign in [-1., 1.] {
                let foot = at + front.cross(Y) * 0.138 * sign;
                m.taper(foot, foot + Y * 0.68, [0.097, 0.132], 5, DARK, WOOD);
            }
            m.stone(at + Y * 1.49, V(0.213, 0.24, 0.215), 7, 0x2a293e, 22.);
            m.taper(
                at + Y * 1.68,
                at + Y * 1.91,
                [0.491, 0.071],
                12,
                cloak,
                CLOTH,
            );
            return;
        }
        visit(
            m,
            a.body.id,
            &Walker {
                feet: at,
                time: seconds,
                lower: 0.,
                yaw: (-front.0).atan2(-front.2),
                stride: if moving { seconds * 12.64 } else { 0. },
                air: false,
                cloak,
                swing: 0.,
                blade_tip: None,
            },
        );
        return;
    }
    if dist > 70. || a.body.kind == Kind::Hare && dist > 39. {
        return;
    }
    let colour = a.body.id as usize;
    let coat = match a.body.kind {
        Kind::Hart => [0xb26837, 0xcb8650, 0x91492b, 0xad562f, 0xe0b279][colour % 5],
        Kind::Boar => [0x5c3a34, 0x7c5040, 0x483035][colour % 3],
        _ => [0xba8664, 0xf5deb8, 0xa39284][colour % 3],
    };
    let rate = if run {
        16.7
    } else if moving {
        7.8
    } else {
        2.3
    };
    let phase = (colour % 171) as f32 * 0.831 + seconds * rate;
    let stride = if run {
        0.32
    } else if moving {
        0.154
    } else {
        0.
    };
    let pose = Pose {
        base: at,
        phase,
        stride,
        side: front.cross(Y),
        forward: front,
        detailed: dist < 11.7,
        bounce: if moving {
            phase.sin().abs() * stride * 0.26
        } else {
            phase.sin() * 0.011
        },
        coat,
    };
    if dist < 18. {
        let r = if a.body.kind == Kind::Hare {
            0.27
        } else {
            0.68
        };
        m.feet.push((at, r));
    }
    if dist >= 23.5 || !detailed {
        distant(m, &pose, a.body.kind);
        return;
    }
    match a.body.kind {
        Kind::Hart => pose.hart(m, chart),
        Kind::Boar => pose.boar(m, chart),
        Kind::Hare => pose.hare(m),
        _ => unreachable!(),
    }
}
