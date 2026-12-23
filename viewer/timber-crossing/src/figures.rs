use crate::{
    acting::{Gesture, Pose},
    performance::{Picture, ease},
};
mod companion;
mod movement;
use crate::actors::freight;
pub(super) use companion::fox;
use movement::{Body, rotation};
mod expression;
use crate::mesh::{CLOTH, Mesh, STONE, WOOD, linear_tint};
use crate::vector::{V, X, Y, Z};

const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
const RIM: [V; 8] = [
    Z,
    V(D, 0., D),
    X,
    V(D, 0., -D),
    V(0., 0., -1.),
    V(-D, 0., -D),
    V(-1., 0., 0.),
    V(-D, 0., D),
];
const INK: u32 = 0x271e24;
const BRASS: u32 = 0xe5aa54;
const LEATHER: u32 = 0x724533;

struct Figure<'a> {
    mesh: &'a mut Mesh,
    at: V,
    basis: [V; 3],
}

impl Figure<'_> {
    fn rotate(&self, p: V) -> V {
        self.basis[0] * p.0 + self.basis[1] * p.1 + self.basis[2] * p.2
    }

    fn joint(&mut self, pivot: V, yaw: f32, pitch: f32, roll: f32) -> Figure<'_> {
        let at = self.point(pivot);
        let basis = rotation(yaw, pitch, roll).map(|axis| self.rotate(axis));
        Figure {
            mesh: self.mesh,
            at,
            basis,
        }
    }

    fn point(&self, p: V) -> V {
        self.at + self.rotate(p)
    }

    fn axes(&mut self, p: V, x: V, y: V, z: V, c: u32, m: f32) {
        let p = self.point(p);
        self.mesh
            .box_axes(p, self.rotate(x), self.rotate(y), self.rotate(z), c, m);
    }

    fn part(&mut self, part: &'static str, at: V, colours: [u32; 4], bend: V) {
        self.mesh.joints.push(crate::rig_data::Joint {
            part,
            at: self.point(at),
            basis: [X, Y, Z].map(|v| self.rotate(v)),
            bend: self.rotate(bend),
            floor: None,
            colours,
        });
    }

    fn taper(&mut self, a: V, b: V, r: [f32; 2], c: u32, m: f32) {
        let (a, b) = (self.point(a), self.point(b));
        self.mesh.taper(a, b, r, 8, c, m);
    }

    fn tri(&mut self, p: [V; 3], out: V, c: u32, m: f32) {
        let p = p.map(|v| self.point(v));
        self.mesh.tri(p, self.rotate(out), c, m);
    }

    fn quad(&mut self, p: [V; 4], out: V, c: u32, m: f32) {
        let p = p.map(|v| self.point(v));
        self.mesh.quad(p, self.rotate(out), c, m);
    }

    fn round(&mut self, p: V, extent: V, c: u32, m: f32) {
        const PROFILE: [(f32, f32); 5] =
            [(-1., 0.), (-0.55, 0.80), (0.03, 1.), (0.66, 0.75), (1., 0.)];
        let ring = |(y, scale): (f32, f32), v: V| {
            p + V(v.0 * extent.0 * scale, y * extent.1, v.2 * extent.2 * scale)
        };
        for pair in PROFILE.windows(2) {
            for (i, &u) in RIM.iter().enumerate() {
                let v = RIM[(i + 1) % RIM.len()];
                let [a, b, d, e] = [
                    ring(pair[0], u),
                    ring(pair[0], v),
                    ring(pair[1], v),
                    ring(pair[1], u),
                ];
                let out = u + v + Y * (pair[0].0 + pair[1].0);
                if pair[0].1 == 0. {
                    self.tri([a, d, e], out, c, m);
                } else if pair[1].1 == 0. {
                    self.tri([a, b, d], out, c, m);
                } else {
                    self.quad([a, b, d, e], out, c, m);
                }
            }
        }
    }
}

struct Wardrobe {
    coat: u32,
    trim: u32,
    trousers: u32,
    skin: u32,
    hair: u32,
}

const WARDROBES: [Wardrobe; 4] = [
    Wardrobe {
        coat: 0xd74c2e,
        trim: 0xff8d57,
        trousers: 0x3f4d44,
        skin: 0xf4b789,
        hair: 0x733322,
    },
    Wardrobe {
        coat: 0x315dbe,
        trim: 0x7299ef,
        trousers: 0x34435e,
        skin: 0xc57956,
        hair: 0x30222b,
    },
    Wardrobe {
        coat: 0x1c947a,
        trim: 0x64cfaa,
        trousers: 0x354a42,
        skin: 0xefbd8e,
        hair: 0x7a4b31,
    },
    Wardrobe {
        coat: 0x7949ab,
        trim: 0xbd82dd,
        trousers: 0x4a3b56,
        skin: 0xcf8963,
        hair: 0x4c2835,
    },
];

pub(super) fn coat_colors() -> [u32; 4] {
    std::array::from_fn(|i| WARDROBES[i].coat)
}

fn tool(f: &mut Figure<'_>, at: V, angle: f32, build: bool, trim: u32) {
    let (z, y) = angle.sin_cos();
    let run = V(0., y, z);
    let edge = X.cross(run);
    f.taper(
        at - run * 0.057,
        at + run * 0.164,
        [0.012, 0.014],
        0xb97a4c,
        WOOD,
    );
    f.taper(
        at - run * 0.052,
        at + run * 0.035,
        [0.016, 0.015],
        LEATHER,
        CLOTH,
    );
    let tip = at + run * 0.157;
    f.taper(
        tip - run * 0.032,
        tip + run * 0.013,
        [0.017, 0.017],
        trim,
        CLOTH,
    );
    if build {
        f.axes(tip, X * 0.047, run * 0.048, edge * 0.111, 0x5d6b7c, STONE);
        for s in [-1., 1.] {
            f.axes(
                tip + edge * (s * 0.059),
                X * 0.052,
                run * 0.054,
                edge * 0.020,
                0xaebdca,
                STONE,
            );
        }
    } else {
        let outline = [
            tip - edge * 0.028 - run * 0.023,
            tip + edge * 0.064 - run * 0.041,
            tip + edge * 0.086 + run * 0.024,
            tip - edge * 0.019 + run * 0.029,
        ];
        let inset = [0.016, 0.007, 0.009, 0.015];
        let left: [V; 4] = std::array::from_fn(|i| outline[i] - X * inset[i]);
        let right: [V; 4] = std::array::from_fn(|i| outline[i] + X * inset[i]);
        f.quad(left, -X, 0x8597a5, STONE);
        f.quad(right, X, 0x8597a5, STONE);
        for (i, &point) in outline.iter().enumerate() {
            let j = (i + 1) % 4;
            let c = if i == 1 { 0xe0edf1 } else { 0x5b6674 };
            f.quad(
                [left[i], left[j], right[j], right[i]],
                point + outline[j] - tip * 2.,
                c,
                STONE,
            );
        }
    }
}

fn lashings(f: &mut Figure<'_>, load: V, pieces: &[V]) {
    // Tangents to the packed logs keep each strap snug even on a partial load.
    let normals = RIM.map(|d| V(0., d.0, d.2));
    let radius = normals.map(|n| 0.041 + pieces.iter().map(|p| n.dot(*p)).fold(0., f32::max));
    let corners: [V; 8] = std::array::from_fn(|i| {
        let tangent = normals[(i + 2) % 8];
        load + normals[i] * radius[i] + tangent * (radius[(i + 1) % 8] / D - radius[i])
    });
    for sign in [-1., 1.] {
        let offset = X * (0.102 * sign);
        for (i, n) in normals.into_iter().enumerate() {
            let a = corners[(i + 7) % 8] + offset;
            let b = corners[i] + offset;
            for (r, lift, color) in [(0.012, 0., LEATHER), (0.005, 0.0015, BRASS)] {
                let width = X * r;
                let d = n * lift;
                f.quad(
                    [a + d - width, a + d + width, b + d + width, b + d - width],
                    n,
                    color,
                    CLOTH,
                );
            }
        }
    }
}

pub fn worker(mesh: &mut Mesh, picture: &Picture, style: usize, pose: Pose) {
    let w = &WARDROBES[style];
    let body = Body::solve(picture, style, pose);
    let carried = picture.carried[style];
    let carrying = carried != 0;
    let palette = [0xffffff, w.coat, w.hair, w.skin].map(linear_tint);
    let mut root = Figure {
        mesh,
        at: body.feet,
        basis: rotation(body.yaw, 0., 0.),
    };
    for s in [-1., 1.] {
        let (heel, pitch) = body.foot(s);
        let mut boot = root.joint(heel, 0., pitch, 0.);
        boot.part("boot", V::default(), palette, V::default());
        let [_, up, front] = rotation(0., pitch, 0.);
        let ankle = heel + up * 0.039 - front * 0.02;
        let hip = body.hips + V(s * 0.073, 0.017, -0.005);
        let leg = ankle - hip;
        let ahead = V(0., -leg.2, leg.1).unit();
        let flex = (0.140_f32.powi(2) - 0.25 * leg.dot(leg))
            .max(0.00022)
            .sqrt();
        let knee = hip.blend(ankle, 0.50) - ahead * flex + X * (s * 0.012);
        root.taper(hip, knee, [0.051, 0.045], w.trousers, CLOTH);
        root.round(knee, V(0.045, 0.046, 0.045), w.trousers, CLOTH);
        root.taper(knee, ankle, [0.044, 0.037], w.trousers, CLOTH);
    }

    let mut f = root.joint(body.hips, body.twist, body.lean, body.bank);
    f.at = f.at - f.rotate(Y * 0.331);
    let coat = V(0., 0.438, 0.001);
    let pack = coat + V(-0.017, 0.035, -0.111);
    let load = body.load;
    f.part("coat", coat, palette, V::default());
    for s in [-1., 1.] {
        let shoulder = V(s * 0.119, 0.534, 0.006);
        let acting = expression::arm(pose, shoulder, s);
        let (elbow, hand) = acting.unwrap_or_else(|| body.hand(s, shoulder));
        f.round(shoulder, V(0.052, 0.055, 0.052), w.coat, CLOTH);
        f.taper(shoulder, elbow, [0.051, 0.041], w.coat, CLOTH);
        f.taper(elbow, hand, [0.039, 0.029], w.coat, CLOTH);
        let cuff = hand.blend(elbow, 0.27);
        f.taper(cuff, hand, [0.041, 0.035], w.trim, CLOTH);
        f.taper(
            cuff,
            cuff.blend(hand, 0.27),
            [0.042, 0.042],
            0xffdb8b,
            CLOTH,
        );
        f.round(elbow, V(0.042, 0.042, 0.042), w.coat, CLOTH);
        if acting.is_some() {
            expression::palm(&mut f, elbow, hand, s, w.skin, pose);
        } else if carrying {
            f.round(hand, V(0.037, 0.026, 0.040), w.skin, CLOTH);
            // Wrap the fingers over the front billet, including a single piece.
            for offset in [-0.017, 0., 0.017] {
                let base = hand + V(offset, -0.001, 0.022);
                let tip = hand + V(offset, 0.031, 0.049);
                f.taper(base, tip, [0.012, 0.009], w.skin, CLOTH);
                f.round(tip, V(0.009, 0.011, 0.009), w.skin, CLOTH);
            }
        } else {
            f.round(hand, V(0.035, 0.038, 0.034), w.skin, CLOTH);
        }
        if s > 0. && !carrying {
            let stowed = pose.reach > 0.;
            let grip = if stowed {
                pack + V(0.093, -0.083, -0.03)
            } else {
                hand
            };
            let angle = if stowed {
                0.34
            } else {
                0.34 - 1.51 * body.windup + 0.97 * body.follow - 0.28 * body.recoil
                    + 0.18 * body.drive * (body.phase * std::f32::consts::TAU).cos()
            };
            tool(&mut f, grip, angle, body.hammer && body.swing > 0., w.trim);
        }
    }
    if carrying {
        let axis = f.rotate(X);
        let top = f.rotate(Y);
        let billets = [
            V(0., 0., 0.),
            V(0., 0., 0.066),
            V(0., 0.055, 0.033),
            V(0., 0.055, -0.033),
        ];
        let pieces = &billets[..usize::from(carried).min(billets.len())];
        for (i, &offset) in pieces.iter().enumerate() {
            let centre = f.point(load + offset);
            freight::billet(f.mesh, centre, axis, top, 0.38 + 0.012 * i as f32, 0.039);
        }
        if pieces.len() > 1 {
            lashings(&mut f, load, pieces);
        }
    }

    let mut head = f.joint(V(0., 0.681, 0.013), body.turn, body.nod, body.tilt);
    let hat = ["ranger", "cap", "straw", "hood"][style];
    head.part("face", V::default(), palette, V::default());
    let brim =
        0.063 * body.recoil - 0.022 * body.drive * (body.phase * std::f32::consts::TAU * 2.).sin();
    head.joint(Y * 0.089, 0., brim, 0.)
        .part(hat, -Y * 0.089, palette, V::default());
    expression::mouth(&mut head, V::default(), pose);
    for side in [-1., 1.] {
        expression::eye(&mut head, V::default(), side, pose, body.blink);
    }
}
