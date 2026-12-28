//! Original test geometry in metres. The expected poses use planar angles,
//! independent of glTF node order, quaternion interpolation and bind matrices.
use std::f32::consts::{PI, TAU};
use taktvale_view::math::V;

pub struct Vertex {
    pub point: V,
    pub normal: V,
    pub uv: [f32; 2],
    pub joint: u8,
    pub tail: u8,
}

pub struct Joint {
    pub name: &'static str,
    pub pivot: V,
    pub angles: [f32; 2],
}

pub struct Figure {
    pub joints: Vec<Joint>,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    pub pixels: Vec<u8>,
    pub offset: V,
    pub travel: f32,
    pub tint: [f32; 3],
}

pub fn rotate(p: V, angle: f32) -> V {
    let (s, c) = angle.to_radians().sin_cos();
    V(c * p.0 - s * p.1, s * p.0 + c * p.1, p.2)
}

pub const SIZE: [u32; 2] = [256, 128];

fn paint(palette: [[u8; 3]; 8]) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            let tile = (x / 64 + y / 64 * 4) as usize;
            let u = x % 64;
            let v = y % 64;
            let stripe = (u + v.abs_diff(32) / 4) % 16;
            let color = match tile {
                0 if (2..=4).contains(&stripe) => palette[6],
                0 if (6..=7).contains(&stripe) => palette[5],
                1 if (u + v / 2) % 7 == 0 => palette[7],
                2 if (13..=16).contains(&v) || (44..=47).contains(&v) => palette[6],
                _ => palette[tile],
            };
            pixels.extend_from_slice(&color);
            pixels.push(255);
        }
    }
    pixels
}

impl Figure {
    fn blank(joints: Vec<Joint>, x: f32, palette: [[u8; 3]; 8], tint: [f32; 3]) -> Self {
        Self {
            joints,
            vertices: vec![],
            indices: vec![],
            pixels: paint(palette),
            offset: V(x, 0., 0.),
            travel: 0.,
            tint,
        }
    }

    fn oval(&mut self, joint: u8, tile: u8, centre: V, radii: V, tilt: f32) {
        let profile: Vec<_> = (0..=12)
            .map(|k| {
                let (y, r) = (PI * (k as f32 / 12. - 0.5)).sin_cos();
                (y, r.max(0.))
            })
            .collect();
        self.turn((joint, tile), centre, radii, tilt, &profile)
    }

    fn turn(
        &mut self,
        (joint, tile): (u8, u8),
        centre: V,
        radii: V,
        tilt: f32,
        profile: &[(f32, f32)],
    ) {
        let start = self.vertices.len() as u16;
        let steps = 24;
        for (row, &(y, r)) in profile.iter().enumerate() {
            let a = profile[row.saturating_sub(1)];
            let b = profile[(row + 1).min(profile.len() - 1)];
            let v = 1. - row as f32 / (profile.len() - 1) as f32;
            for col in 0..=steps {
                let u = col as f32 / steps as f32;
                let (s, c) = (TAU * u).sin_cos();
                let p = V(radii.0 * r * c, radii.1 * y, radii.2 * r * s);
                let n = V(
                    (b.0 - a.0) * c / radii.0,
                    (a.1 - b.1) / radii.1,
                    (b.0 - a.0) * s / radii.2,
                );
                self.vertices.push(Vertex {
                    point: centre + rotate(p, tilt),
                    normal: rotate(n, tilt).unit(),
                    uv: [
                        (f32::from(tile % 4) * 64. + 1. + u * 62.) / 256.,
                        (f32::from(tile / 4) * 64. + 1. + v * 62.) / 128.,
                    ],
                    joint,
                    tail: 0,
                });
                if row > 0 && col > 0 {
                    let d = start + row as u16 * (steps + 1) + col;
                    let a = d - steps - 2;
                    if profile[row - 1].1 > 0. {
                        self.indices.extend([a, d - 1, a + 1]);
                    }
                    if r > 0. {
                        self.indices.extend([a + 1, d - 1, d]);
                    }
                }
            }
        }
    }

    pub fn translation(&self, t: f32) -> V {
        V(0., self.travel * (t - 1.), 0.)
    }

    pub fn expected(&self, joint: usize, p: V, seconds: f32) -> V {
        let t = seconds.min(2.);
        let mut result = p;
        for node in self.joints[..=joint].iter().rev() {
            let [a, b] = node.angles;
            result = node.pivot + rotate(result - node.pivot, a + (b - a) * t * 0.5);
        }
        result + self.translation(t) + self.offset
    }

    pub fn normal(&self, v: &Vertex, t: f32) -> V {
        // A weighted sum of planar rotations is a scaled rotation in XY.
        // The inverse transpose keeps Z unchanged and divides XY by that scale.
        let axis = |joint: usize| {
            let angle: f32 = self.joints[..=joint]
                .iter()
                .map(|j| j.angles[0] + (j.angles[1] - j.angles[0]) * t.min(2.) * 0.5)
                .sum();
            rotate(V(1., 0., 0.), angle)
        };
        let a = axis(v.joint.into()).blend(axis(1), f32::from(v.tail) / 255.);
        let d = a.dot(a);
        let V(x, y, z) = v.normal;
        V((a.0 * x - a.1 * y) / d, (a.1 * x + a.0 * y) / d, z).unit()
    }

    pub fn position(&self, v: &Vertex, seconds: f32) -> V {
        let p = self.expected(v.joint.into(), v.point, seconds);
        if v.tail == 0 {
            p
        } else {
            p.blend(self.expected(1, v.point, seconds), f32::from(v.tail) / 255.)
        }
    }
}

pub fn fish() -> Figure {
    let mut f = Figure::blank(
        vec![
            Joint {
                name: "body",
                pivot: V::default(),
                angles: [-6., 8.],
            },
            Joint {
                name: "tail",
                pivot: V(-0.45, 0., 0.),
                angles: [-38., 42.],
            },
        ],
        -0.83,
        [
            [27, 153, 168],
            [235, 87, 46],
            [41, 141, 159],
            [18, 31, 56],
            [250, 237, 199],
            [8, 84, 117],
            [249, 204, 89],
            [254, 167, 66],
        ],
        [0.92, 1., 1.],
    );
    f.travel = 0.14;
    f.oval(0, 0, V(0.10, 0., 0.), V(0.62, 0.35, 0.235), 0.);
    for v in &mut f.vertices {
        v.tail = ((-v.point.0 - 0.25) * 850.).clamp(0., 254.) as u8;
    }
    for sign in [-1., 1.] {
        f.oval(
            1,
            1,
            V(-0.61, sign * 0.14, 0.),
            V(0.11, 0.27, 0.046),
            sign * 45.,
        );
        f.oval(
            0,
            1,
            V(-0.07, sign * 0.31, 0.),
            V(0.25, 0.115, 0.038),
            -sign * 24.,
        );
        f.oval(
            0,
            4,
            V(0.46, 0.075, sign * 0.18),
            V(0.091, 0.094, 0.034),
            0.,
        );
        f.oval(
            0,
            3,
            V(0.48, 0.08, sign * 0.206),
            V(0.056, 0.058, 0.024),
            0.,
        );
        f.oval(
            0,
            4,
            V(0.497, 0.102, sign * 0.228),
            V(0.014, 0.014, 0.009),
            0.,
        );
        f.oval(
            0,
            1,
            V(0.05, -0.10, sign * 0.228),
            V(0.21, 0.093, 0.033),
            24.,
        );
    }
    f
}

pub fn lamp() -> Figure {
    let base = V(-0.16, -0.57, 0.);
    let elbow = V(-0.47, 0.08, 0.);
    let top = V(0.24, 0.50, 0.);
    let mut f = Figure::blank(
        vec![
            Joint {
                name: "stand",
                pivot: base,
                angles: [0., 0.],
            },
            Joint {
                name: "arm",
                pivot: elbow,
                angles: [-28., 12.],
            },
            Joint {
                name: "shade",
                pivot: top,
                angles: [15., -48.],
            },
        ],
        0.86,
        [
            [217, 77, 33],
            [219, 164, 77],
            [59, 87, 97],
            [31, 50, 70],
            [255, 242, 168],
            [120, 41, 36],
            [253, 185, 59],
            [244, 214, 133],
        ],
        [1., 0.93, 0.88],
    );
    let rod = [
        (-1., 0.),
        (-1., 0.83),
        (-0.9, 1.),
        (0.9, 1.),
        (1., 0.83),
        (1., 0.),
    ];
    f.turn(
        (0, 2),
        base - V(0., 0.055, 0.),
        V(0.35, 0.070, 0.32),
        0.,
        &rod,
    );
    f.turn(
        (0, 6),
        base + V(0., 0.023, 0.),
        V(0.26, 0.025, 0.245),
        0.,
        &rod,
    );
    for (joint, a, b) in [(0, base, elbow), (1, elbow, top)] {
        let d = b - a;
        for z in [-0.074, 0.074] {
            f.turn(
                (joint, 1),
                (a + b) * 0.5 + V(0., 0., z),
                V(0.038, d.length() * 0.5, 0.038),
                (-d.0).atan2(d.1).to_degrees(),
                &rod,
            );
        }
        f.oval(joint, 3, a, V(0.102, 0.102, 0.14), 0.);
        let front = if joint == 0 { 0.31 } else { 0.12 };
        f.oval(joint, 6, a + V(0., 0., front), V(0.047, 0.047, 0.031), 0.);
    }
    f.turn((2, 3), top, V(0.09, 0.115, 0.09), 0., &rod);
    f.turn(
        (2, 0),
        top,
        V(0.32, 0.35, 0.32),
        0.,
        &[
            (-1., 0.),
            (-1., 1.),
            (-0.91, 1.),
            (-0.45, 0.78),
            (-0.17, 0.51),
            (-0.09, 0.28),
            (-0.09, 0.),
        ],
    );
    f.turn(
        (2, 6),
        top + V(0., -0.34, 0.),
        V(0.332, 0.022, 0.332),
        0.,
        &rod,
    );
    f.oval(2, 4, top + V(0., -0.34, 0.), V(0.152, 0.16, 0.152), 0.);
    f
}
