//! Timber Crossing workshop parts. Positive Z faces the camera in the rest pose.
use crate::form::*;
use std::f32::consts::{PI, TAU};

mod companion;
mod hats;

const fn wool(rgb: u32) -> Paint {
    Paint(rgb, 8, 0)
}
const fn tinted(rgb: u32, slot: u8) -> Paint {
    Paint(rgb, 8, slot)
}
const COAT: Paint = tinted(0xffffff, 1);
const HAIR: Paint = tinted(0xffffff, 2);
const SKIN: Paint = tinted(0xffffff, 3);
const CREAM: Paint = wool(0xffe4a7);
const OAT: Paint = wool(0xe4b578);
const PINE: Paint = wool(0x18615c);
const BOOT: Paint = wool(0x412636);
const HIDE: Paint = wool(0x763728);
const RUSSET: Paint = wool(0xa5522e);
const TOFFEE: Paint = wool(0xd88645);
const BLACK: Paint = wool(0x211626);
const LIGHT: Paint = Paint(0xfff5dc, 3, 0);

pub fn design(d: &mut Draft) {
    let axes = [X, Y, Z];
    let h = V(0., 0.681, 0.013);
    face(d.start("face", h, axes));
    coat(d.start("coat", V(0., 0.438, 0.001), axes));
    boot(d.start("boot", V(0.078, 0.046, 0.02), axes));
    hats::design(d, h);
    companion::design(d);
}

fn dome(m: &mut Form, p: V, size: V, c: Paint) {
    m.ball(p, size, 8, c);
}

fn thread(m: &mut Form, n: usize, f: impl Fn(f32) -> V, r: f32, c: Paint) {
    m.stroke(&samples(n, f), r, 5, c);
}

fn piping(m: &mut Form, at: V, w: f32, d: f32, r: f32, c: Paint) {
    m.ring(at, X * w, Z * d, r, 18, c);
}

fn bead(m: &mut Form, p: V, r: f32, c: Paint) {
    dome(m, p, V(r, r, r * 0.64), c);
}

// The tips sweep away from the brow, leaving room for the live eyelid curves.
fn face(m: &mut Form) {
    m.ball(V(0., 0.006, -0.025), V(0.133, 0.129, 0.119), 18, HAIR);
    m.lathe(
        Z * 0.014,
        &[
            (-0.106, 0.035, 0.035),
            (-0.092, 0.081, 0.070),
            (-0.065, 0.111, 0.090),
            (-0.031, 0.125, 0.101),
            (0.006, 0.125, 0.101),
            (0.052, 0.119, 0.096),
            (0.086, 0.099, 0.080),
            (0.105, 0.068, 0.056),
        ],
        24,
        SKIN,
    );
    for s in [-1., 1.] {
        let x = X * s;
        let ear = x * 0.12 - Y * 0.019 + Z * 0.017;
        m.ball(ear, V(0.029, 0.034, 0.023), 10, SKIN);
        m.ball(
            ear + x * 0.009 + Z * 0.017,
            V(0.013, 0.019, 0.008),
            8,
            tinted(0xe99391, 3),
        );
        let cheek = V(s * 0.076, -0.030, 0.094);
        let out = V(0.53 * s, -0.05, 0.84);
        let side = V(0.84 * s, 0., -0.53);
        m.oval(
            cheek,
            [side * 0.029, Y * 0.013, out * 0.005],
            12,
            tinted(0xffa18f, 3),
        );
        for (j, x) in [-0.014, 0.001, 0.014].into_iter().enumerate() {
            bead(
                m,
                cheek + side * x + out * 0.005 + Y * (if j == 1 { 0.003 } else { -0.001 }),
                0.0026,
                tinted(0xb47971, 3),
            );
        }
        for i in 0..6 {
            let t = i as f32 / 5.;
            let a = t * 1.88 + 1.03;
            let dir = V(s * a.sin(), 0., a.cos());
            let p = dir * 0.106 + V(0., 0.067, -0.004);
            let q = dir * 0.122 + V(0., 0.013, -0.006);
            let tip = dir * (0.13 - t * 0.027)
                + V(
                    s * 0.007,
                    -0.043 - t * 0.041 - 0.012 * (i % 2) as f32,
                    -0.027,
                );
            m.spine(
                &[
                    (p, 0.027),
                    (q, 0.027),
                    (q.blend(tip, 0.61) + dir * 0.004, 0.021),
                    (tip, 0.002),
                ],
                8,
                if i % 2 == 0 {
                    HAIR
                } else {
                    tinted(0xd4bac4, 2)
                },
            );
        }
    }
    // A short swept fringe and one longer lock give the face an asymmetric silhouette.
    for i in 0..6 {
        let t = i as f32 / 5.;
        let x = 0.19 * t - 0.095;
        let z = 0.112 - 0.038 * (x / 0.10).powi(2);
        let v = V(x, 0.067, z - 0.003);
        let tip = v + V(0.024 - 0.051 * t, -0.023 + 0.014 * (t * 8.2).sin(), 0.005);
        m.spine(
            &[
                (v + V(-0.015, 0.015, -0.032), 0.019),
                (v, 0.023),
                (v.blend(tip, 0.68) + Z * 0.006, 0.017),
                (tip, 0.001),
            ],
            8,
            if i == 1 || i == 4 {
                tinted(0xdcbdc8, 2)
            } else {
                HAIR
            },
        );
    }
    m.ball(
        V(0., -0.02, 0.114),
        V(0.0145, 0.011, 0.0115),
        12,
        tinted(0xffd2b8, 3),
    );
}

fn coat(m: &mut Form) {
    let o = V::default();
    m.lathe(
        o,
        &[
            (-0.130, 0.135, 0.101),
            (-0.126, 0.155, 0.114),
            (-0.112, 0.158, 0.117),
            (-0.056, 0.134, 0.106),
            (-0.032, 0.138, 0.106),
            (0.036, 0.149, 0.111),
            (0.080, 0.146, 0.099),
            (0.109, 0.114, 0.088),
            (0.131, 0.077, 0.060),
        ],
        20,
        COAT,
    );
    piping(m, -Y * 0.119, 0.155, 0.115, 0.006, tinted(0xffb488, 1));
    piping(m, -Y * 0.105, 0.156, 0.116, 0.0028, OAT);
    m.lathe(
        o,
        &[
            (-0.079, 0.151, 0.117),
            (-0.071, 0.150, 0.118),
            (-0.043, 0.147, 0.116),
            (-0.038, 0.143, 0.11),
        ],
        20,
        HIDE,
    );
    for (h, x, z) in [(-0.075, 0.150, 0.118), (-0.044, 0.146, 0.116)] {
        piping(m, Y * h, x, z, 0.003, TOFFEE);
    }
    let buckle = V(0., -0.061, 0.12);
    m.ring(buckle, X * 0.031, Y * 0.021, 0.005, 12, BRASS);
    m.line(
        buckle - X * 0.006 + Z * 0.002,
        buckle + X * 0.031,
        0.0035,
        EDGE,
    );
    for i in 0..3 {
        let y = -0.022 + 0.04 * i as f32;
        let p = V(0., y, 0.111 - 0.004 * (i as f32 - 1.).powi(2));
        m.line(p - X * 0.037, p + X * 0.031, 0.006, HIDE);
        m.spine(
            &[
                (p - X * 0.012 + Z * 0.008, 0.006),
                (p + X * 0.016 + Z * 0.008, 0.009),
                (p + X * 0.028 + Z * 0.008, 0.004),
            ],
            6,
            CREAM,
        );
    }
    let pack = V(0., 0.035, -0.118);
    m.lathe(
        pack,
        &[
            (-0.111, 0.068, 0.038),
            (-0.096, 0.099, 0.057),
            (0.067, 0.104, 0.055),
            (0.085, 0.081, 0.045),
        ],
        12,
        RUSSET,
    );
    let roll = pack + V(0., 0.092, -0.003);
    m.spine(
        &[
            (roll - X * 0.134, 0.032),
            (roll - X * 0.123, 0.046),
            (roll + X * 0.123, 0.046),
            (roll + X * 0.134, 0.032),
        ],
        12,
        PINE,
    );
    for s in [-1., 1.] {
        let x = X * s;
        let path = |u: f32| {
            let a = V(s * 0.087, -0.047, 0.086);
            let b = V(s * 0.116, 0.14, 0.088);
            let c = V(s * 0.078, 0.136, -0.113);
            curve(a, b, c, u) + Z * (u * (1. - u) * 0.058)
        };
        thread(m, 8, path, 0.014, HIDE);
        thread(m, 8, |u| path(u) + V(0., 0.007, 0.008), 0.008, RUSSET);
        bead(m, path(0.13) + Z * 0.012, 0.006, EDGE);
        m.ring(roll + x * 0.077, Y * 0.046, Z * 0.046, 0.009, 10, HIDE);
        let p = pack + x * 0.052 - Z * 0.045;
        m.line(p - Y * 0.03, p + Y * 0.05, 0.009, HIDE);
        bead(m, p - Z * 0.009, 0.011, BRASS);
    }
    let bag = V(0.118, -0.068, 0.07);
    m.lathe(
        bag,
        &[
            (-0.035, 0.031, 0.016),
            (-0.026, 0.047, 0.033),
            (0.025, 0.045, 0.032),
            (0.034, 0.038, 0.019),
        ],
        12,
        RUSSET,
    );
    m.ball(
        bag + V(0., 0.016, 0.023),
        V(0.044, 0.021, 0.018),
        10,
        TOFFEE,
    );
    bead(m, bag + Z * 0.041 + Y * 0.007, 0.008, BRASS);
    let scarf = Y * 0.135 + Z * 0.005;
    m.lathe(
        scarf,
        &[
            (-0.047, 0.092, 0.085),
            (-0.031, 0.135, 0.110),
            (0., 0.143, 0.121),
            (0.025, 0.12, 0.108),
            (0.029, 0.089, 0.075),
        ],
        20,
        PINE,
    );
    for (y, r, c) in [
        (0.011, 0.015, wool(0x329888)),
        (-0.012, 0.011, wool(0x24847f)),
        (-0.025, 0.004, CREAM),
    ] {
        thread(
            m,
            24,
            |t| {
                let a = t * TAU;
                scarf + V(0.134 * a.cos(), y + 0.017 * a.cos(), 0.114 * a.sin())
            },
            r,
            c,
        );
    }
    let pin = scarf + V(-0.071, -0.019, 0.109);
    dome(m, pin, V(0.035, 0.039, 0.029), PINE);
    m.ring(pin + Z * 0.027, X * 0.022, Y * 0.023, 0.004, 12, BRASS);
    m.jewel(pin + Z * 0.03, X * 0.012, Y * 0.02, Z * 0.008, EDGE);
    for (i, (dx, dy)) in [(-0.042, -0.112), (0.022, -0.084)].into_iter().enumerate() {
        let path = |t: f32| pin + V(dx * t, dy * t, 0.028 * (PI * t).sin() + 0.017 * t);
        m.rings(
            8,
            5,
            |j, a| path(j as f32 / 4.) + V(0.023 * a.cos(), -0.005 * a.cos(), 0.009 * a.sin()),
            if i == 0 { wool(0x21766c) } else { PINE },
            true,
        );
        let p = path(0.85) + Z * 0.011;
        m.line(p - X * 0.021, p + X * 0.021 - Y * 0.009, 0.003, CREAM);
    }
}

fn boot(m: &mut Form) {
    m.lathe(
        V::default(),
        &[
            (-0.046, 0.052, 0.084),
            (-0.031, 0.057, 0.089),
            (-0.021, 0.057, 0.088),
        ],
        12,
        BOOT,
    );
    m.lathe(
        V::default(),
        &[
            (-0.025, 0.058, 0.089),
            (-0.008, 0.055, 0.087),
            (0.016, 0.051, 0.076),
            (0.039, 0.043, 0.049),
        ],
        14,
        HIDE,
    );
    let ankle = V(0., 0.04, -0.02);
    m.lathe(
        ankle,
        &[
            (-0.039, 0.046, 0.052),
            (0.034, 0.045, 0.048),
            (0.057, 0.051, 0.053),
        ],
        12,
        BOOT,
    );
    piping(m, ankle + Y * 0.04, 0.049, 0.052, 0.011, RUSSET);
    piping(m, ankle + Y * 0.052, 0.05, 0.05, 0.005, OAT);
    for (height, front) in [(0.010, 0.082), (0.024, 0.069)] {
        thread(
            m,
            8,
            |t| {
                let a = (t - 0.5) * 1.22;
                V(a.sin() * 0.052, height - 0.004 * a.cos(), a.cos() * front)
            },
            0.0036,
            TOFFEE,
        );
        for s in [-1., 1.] {
            bead(
                m,
                V(0.030 * s, height - 0.003, front * 0.826),
                0.0056,
                BRASS,
            );
        }
    }
}
