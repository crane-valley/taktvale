use crate::{math::*, mesh::*};
use std::f32::consts::TAU;

pub(super) fn bundle(m: &mut Mesh, p: V, direction: V, size: f32) {
    let along = direction.unit();
    let side = Y.cross(along).unit();
    let up = along.cross(side);
    let edge = |u: f32| {
        let (s, c) = (TAU * u / 12.).sin_cos();
        side * c + up * s
    };
    for (log, (x, y, len)) in [
        (-0.216, 0., 0.78),
        (0.211, 0.025, 0.74),
        (-0.021, 0.374, 0.81),
    ]
    .into_iter()
    .enumerate()
    {
        let mid = p + (side * x + up * y) * size;
        let d = along * (len * size);
        let shape = |i: usize| {
            let angle = i % 12;
            let variation = [1., 0.94, 1.023, 1., 0.95][(angle + 2 * log) % 5];
            edge(angle as f32 + log as f32 * 0.33) * (0.221 * variation * size)
        };
        for i in 0..12 {
            let (a, b) = (shape(i), shape(i + 1));
            let shade = [0x73351e, 0x95502c, 0x8c4427, 0x572815, 0x793a23][(i + log) % 5];
            m.quad(
                [mid - d + a, mid - d + b, mid + d + b, mid + d + a],
                a + b,
                shade,
                WOOD,
            );
            for sign in [-1., 1.] {
                let face = mid + d * sign;
                let n = along * sign;
                let rim = |r: f32| [face + a * r, face + b * r];
                let mut outside = rim(1.);
                for (r, tint) in [(0.84, 0x69331f), (0.56, 0xf4b775), (0.47, 0xc5773b)] {
                    let inner = rim(r);
                    m.quad([outside[0], outside[1], inner[1], inner[0]], n, tint, WOOD);
                    outside = inner;
                }
                m.tri([face, outside[0], outside[1]], n, 0xf2a957, WOOD);
                let band = mid + d * (0.43 * sign);
                let u = along * (0.042 * size);
                m.quad(
                    [
                        band - u + a * 1.055,
                        band - u + b * 1.055,
                        band + u + b * 1.055,
                        band + u + a * 1.055,
                    ],
                    a + b,
                    0xe8a448,
                    WOOD,
                );
            }
        }
    }
}
