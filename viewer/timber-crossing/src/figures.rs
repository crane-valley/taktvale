use crate::acting::Pose;
use crate::actors::freight;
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
    yaw: f32,
    pitch: f32,
}

impl Figure<'_> {
    fn rotate(&self, p: V) -> V {
        if self.pitch == 0. {
            return p.offset(self.yaw);
        }
        let (s, c) = self.pitch.sin_cos();
        V(p.0, c * p.1 - s * p.2, s * p.1 + c * p.2).offset(self.yaw)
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

fn tool(f: &mut Figure<'_>, at: V, progress: f32, lift: f32, build: bool, trim: u32) {
    let angle = 0.34 + lift * (-1.28 + 2.95 * progress);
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

pub fn worker(
    mesh: &mut Mesh,
    seat: u8,
    feet: V,
    pose: Pose,
    gait: f32,
    (work, build): (f32, bool),
    carried: u16,
) {
    let yaw = pose.yaw;
    let style = usize::from(seat.clamp(1, 4) - 1);
    let w = &WARDROBES[style];
    let mut f = Figure {
        mesh,
        at: feet,
        yaw,
        pitch: 0.,
    };
    let stride = gait.clamp(-1., 1.);
    let work = work.clamp(0., 1.);
    let bob = stride.abs() * 0.015;
    let carrying = carried != 0;
    let load = V(0., 0.410 + bob, 0.241 + 0.014 * stride.abs());
    let lift = (work * 4.).min(1.);
    let strike = ((work - 0.26) / 0.74).clamp(0., 1.);
    let strike = strike * strike * (3. - 2. * strike);
    let coat = V(0., 0.438 + bob, 0.001);
    let palette = [0xffffff, w.coat, w.hair, w.skin].map(linear_tint);
    f.part("coat", coat, palette, V::default());
    let pack = coat + V(-0.017, 0.035, -0.111);
    for s in [-1., 1.] {
        let d = stride * s;
        let boot_y = 0.046 + d.max(0.) * 0.043;
        let ankle = V(s * 0.078, boot_y + 0.039, 0.084 * d);
        let knee = V(s * 0.078, 0.191 + bob * 0.48, 0.025 + 0.055 * d);
        let hip = V(s * 0.073, 0.349 + bob, -0.005);
        f.taper(hip, knee, [0.051, 0.045], w.trousers, CLOTH);
        f.taper(knee, ankle, [0.042, 0.037], w.trousers, CLOTH);
        let boot = V(ankle.0, boot_y, ankle.2 + 0.020);
        f.part("boot", boot, palette, V::default());
        let shoulder = V(s * 0.119, 0.534 + bob, 0.006);
        let idle = V(s * 0.159, 0.337 + bob, 0.019 - d * 0.092);
        let hand = if carrying {
            load + V(s * 0.145, -0.046, 0.028)
        } else if s > 0. {
            let backswing = V(0.198, 0.626 + bob, -0.128);
            let contact = V(0.166, 0.394 + bob, 0.239);
            idle.blend(backswing.blend(contact, strike), lift)
        } else {
            idle + V(-0.008, 0.011, 0.042) * lift
        };
        let acting = expression::arm(pose, shoulder, s);
        let (elbow, hand) = acting.unwrap_or_else(|| {
            (
                shoulder.blend(hand, 0.54) + V(s * 0.023, -0.022, -0.016),
                hand,
            )
        });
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
        if acting.is_some() {
            f.round(elbow, V(0.042, 0.042, 0.042), w.coat, CLOTH);
            expression::palm(&mut f, elbow, hand, s, w.skin, pose);
        } else {
            f.round(hand, V(0.035, 0.038, 0.034), w.skin, CLOTH);
        }
        if s > 0. && !carrying {
            let grip = if pose.reach > 0. {
                pack + V(0.093, -0.083, -0.03)
            } else {
                hand
            };
            tool(&mut f, grip, strike, lift, build, w.trim);
        }
    }
    if carrying {
        let axis = X.offset(yaw);
        let billets = [
            V(0., 0., 0.),
            V(0., 0., 0.066),
            V(0., 0.055, 0.033),
            V(0., 0.055, -0.033),
        ];
        let pieces = &billets[..usize::from(carried).min(billets.len())];
        for (i, &offset) in pieces.iter().enumerate() {
            let centre = f.point(load + offset);
            freight::billet(f.mesh, centre, axis, 0.38 + 0.012 * i as f32, 0.039);
        }
        if pieces.len() > 1 {
            lashings(&mut f, load, pieces);
        }
    }

    let h = V(0., 0.681 + bob, 0.013 + 0.016 * strike * lift);
    let h = if pose.turn != 0. || pose.pitch != 0. {
        f.at = f.point(h);
        f.yaw += pose.turn;
        f.pitch = pose.pitch;
        V(0., 0., 0.)
    } else {
        h
    };
    let hat = ["ranger", "cap", "straw", "hood"][style];
    f.part("face", h, palette, V::default());
    f.part(hat, h, palette, V::default());
    expression::mouth(&mut f, h, pose);
    for side in [-1., 1.] {
        expression::eye(&mut f, h, side, pose);
    }
}

const COPPER: u32 = 0xeb702a;
const SOCK: u32 = 0x442632;

pub fn fox(mesh: &mut Mesh, feet: V, yaw: f32, gait: f32, time: f32) {
    let mut f = Figure {
        mesh,
        at: feet,
        yaw,
        pitch: 0.,
    };
    let stride = gait.clamp(-1., 1.);
    let bob = stride.abs() * 0.015;
    let sway = (time * 3.4).sin() * 0.086 + 0.028 * stride;
    let origin = Y * bob;
    let plain = [0xffffff; 4];
    f.part("fox_tail", origin, plain, X * sway);
    f.part("fox_body", origin, plain, V::default());
    for front in [false, true] {
        let z = if front { 0.156 } else { -0.172 };
        for s in [-1., 1.] {
            let phase = stride * s * if front { 1. } else { -1. };
            let lift = phase.max(0.) * 0.041;
            let hip = V(s * 0.088, 0.275 + bob, z);
            let knee = V(
                s * 0.108,
                0.126 + lift * 0.62,
                z + 0.043 * phase + if front { 0.011 } else { 0.049 },
            );
            let ankle = V(s * 0.112, 0.046 + lift, z + 0.082 * phase);
            f.taper(
                hip,
                knee,
                [if front { 0.040 } else { 0.055 }, 0.032],
                COPPER,
                CLOTH,
            );
            f.round(knee, V(0.033, 0.033, 0.033), SOCK, CLOTH);
            f.taper(knee, ankle, [0.033, 0.025], SOCK, CLOTH);
            f.round(
                ankle + V(0., -0.018, 0.020),
                V(0.033, 0.027, 0.050),
                SOCK,
                CLOTH,
            );
        }
    }

    let head = V(0., 0.434 + bob, 0.238 + stride.abs() * 0.011);
    f.part("fox_head", head, plain, V::default());
    for (s, ear) in [(-1., "ear_l"), (1., "ear_r")] {
        let tilt = (time * 2.4 + s).sin() * 0.009;
        f.part(ear, head, plain, X * tilt);
    }
}
