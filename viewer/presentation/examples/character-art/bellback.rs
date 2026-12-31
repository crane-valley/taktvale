mod carapace;
mod crown;
mod limbs;
mod mane;
use crate::form::*;
use std::f32::consts::{PI, TAU};

const VERDIGRIS: Paint = Paint(0x288c82, 19, 1);
const JADE_BLUE: Paint = Paint(0x13545e, 19, 1);
const PLATE: Paint = Paint(0x173846, 19, 1);
const PITCH: Paint = Paint(0x121528, 24, 0);
const SEAFOAM: Paint = Paint(0x65c9ae, 19, 1);
const COPPER: Paint = Paint(0xb15a2b, 6, 0);
const IVORY: Paint = Paint(0xffdda0, 21, 0);
const RED: Paint = Paint(0x962824, 19, 0);
const ROPE: Paint = Paint(0xc47a41, 23, 0);

pub fn design(d: &mut Draft) {
    let axes = [X, Y, Z];
    let shell = Y * 1.665;
    let skull = V(0., 2.38, -1.988);
    crown::head(d.start("visor", skull, axes));
    crown::flank(d.start("cheek", skull, axes));
    crown::jaw(d.start("jaw", skull + V(0., -0.245, -0.47), axes));
    crown::antler(d.start("antler", skull + V(0.67, 0.56, -0.18), axes));
    carapace::body(d.start("shell", shell, axes));
    carapace::bell(d.start("bell", shell + V(0., 1.54, 0.19), axes));
    carapace::flag(d.start("standard", shell + V(1.1, 0.85, 0.635), axes));
    carapace::tail(d.start("tail", shell + Z * 1.32, axes));
    limbs::upper(d.start("shoulder", shell + X * 1.31 - Y * 0.33, [Y, X, -Z]));
    limbs::shin(d.start("shin", V(2.3, 1.88, 0.), [-Z, -Y, -X]));
    limbs::claw(d.start("claw", V(2.75, 0.21, 0.), [Z, Y, -X]));
}

fn cord(m: &mut Form, path: impl Fn(f32) -> V, r: f32, n: usize, c: Paint) {
    m.stroke(&samples(n, path), r, 6, c);
}

fn fringe(m: &mut Form, p: V, h: f32) {
    m.line(p, p - Y * (h * 0.27), 0.022, RED);
    let q = p - Y * (h * 0.29);
    m.ball(q, V(0.075, 0.081, 0.075), 10, BRASS);
    m.ball(q - Y * 0.081, V(0.052, 0.055, 0.052), 8, GEM);
    let stem = q - Y * 0.14;
    m.ring(stem, X * 0.055, Z * 0.055, 0.018, 9, BRASS);
    for i in 0..6 {
        let a = TAU * i as f32 / 6.;
        let side = X * a.cos() + Z * a.sin();
        m.spine(
            &[
                (stem + side * 0.036, 0.026),
                (p - Y * (h * 0.78) + side * 0.044, 0.038),
                (p - Y * h + side * 0.069 + Z * 0.071, 0.029),
            ],
            6,
            if i % 3 == 0 { ROPE } else { RED },
        );
    }
}

fn band(m: &mut Form, a: V, b: V, r: f32, c: Paint) {
    m.spine(
        &[
            (a, r * 0.92),
            (a.blend(b, 0.18), r),
            (a.blend(b, 0.85), r),
            (b, r * 0.93),
        ],
        14,
        c,
    );
}
