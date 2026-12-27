//! The lake court: a quiet stone floor, then lacquer, foliage and open water.

mod architecture;
mod landscape;
mod trail;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Layer {
    Terrain,
    Prop { at: [i32; 2] },
    Landmark { at: [i32; 2] },
    Grove,
    GroundCover,
    Court,
    Guardian,
    Activity,
}

pub(crate) fn expedition(
    mission: &taktvale_action::frontier::Mission,
    marks: &[taktvale_bellback::landmarks::Landmark],
    mut record: impl FnMut(Layer, u32),
) -> anyhow::Result<Mesh> {
    let mut mesh = Mesh::default();
    trail::landscape(&mut mesh, mission, marks, &mut record)?;
    paving(&mut mesh);
    architecture::arrival(&mut mesh);
    record(Layer::Court, mesh.count());
    Ok(mesh)
}

use std::f32::consts::TAU;
use taktvale_bellback::{
    math::{V, X, Y, Z},
    mesh::{GOLD, Mesh, Noise, STONE},
};

const LAKE: f32 = -1.45;

pub(crate) fn court() -> Mesh {
    let mut mesh = Mesh::default();
    landscape::lake(&mut mesh);
    let shores = landscape::shores(&mut mesh);
    paving(&mut mesh);
    architecture::build(&mut mesh);
    landscape::groves(&mut mesh, &shores);
    mesh
}

fn paving(m: &mut Mesh) {
    const SLATE: [u32; 7] = [
        0x343b3c, 0x363e3d, 0x3d4240, 0x414541, 0x3d403a, 0x383c38, 0x373f40,
    ];
    let mut rng = Noise::seed(0xac43_8e16);
    m.block(V(0., -0.71, 0.), V(30., 1.40, 30.), 0x292e33, STONE);
    m.block(V(0., -0.94, 0.), V(30.37, 0.20, 30.37), 0x363632, STONE);
    // Unequal courses and staggered transverse joints keep the floor quiet at play distance.
    let mut north = -15.;
    for depth in [3.7, 4.3, 3.2, 4.7, 3.4, 4.0, 3.1, 3.6] {
        let mut west = -15.;
        while west < 14.99 {
            let width = rng.between(2.7, 5.05);
            let east = if 15. - west - width < 1.25 {
                15.
            } else {
                west + width
            };
            let inset = 0.018;
            let y = -0.002;
            let (a, b) = (west + inset, east - inset);
            let (c, d) = (north + inset, north + depth - inset);
            m.quad(
                [V(a, y, c), V(a, y, d), V(b, y, d), V(b, y, c)],
                Y,
                rng.choice(&SLATE),
                STONE,
            );
            west = east;
        }
        north += depth;
    }

    for (radius, width, shade) in [
        (0.56, 0.018, 0x69532d),
        (1.90, 0.018, 0x594a2e),
        (4.47, 0.021, 0x7a5d36),
        (5.76, 0.023, 0x776143),
        (5.89, 0.013, 0x5c4b34),
    ] {
        gold_line(m, 96, |a| radial(a) * radius, width, shade);
    }
    for i in 0..8 {
        let a = TAU * i as f32 / 8.;
        // Eight arcs suggest overlapping bell waves, leaving an open center.
        gold_line(
            m,
            28,
            |t| {
                let r = 3.13 + 1.19 * t.cos();
                radial(a + 0.31 * t.sin()) * r
            },
            0.022,
            if i % 2 == 0 { 0x6e5733 } else { 0x67512e },
        );
        let p = radial(a + TAU / 16.) * 5.12;
        let tangent = p.cross(Y).unit();
        let across = p.unit();
        m.quad(
            [
                p + across * 0.22,
                p + tangent * 0.066,
                p - across * 0.22,
                p - tangent * 0.066,
            ],
            Y,
            0x795d34,
            GOLD,
        );
    }

    for side in 0..4 {
        let heading = TAU * side as f32 / 4.;
        let right = X.offset(heading);
        let front = Z.offset(heading);
        let edge = front * 14.03;
        for i in 0..20 {
            let x = (i as f32 - 9.5) * 1.425;
            let p = front * 14.62 + right * x;
            let tone = [0x46463d, 0x4e4c40, 0x43443b, 0x49483a][(i + side) % 4];
            m.box_axes(
                p - Y * 0.0007,
                right * 1.395,
                Y * 0.0014,
                front * 0.65,
                tone,
                STONE,
            );
            if i % 2 == 0 {
                let p = p + Y * 0.00035;
                m.quad(
                    [
                        p - right * 0.13,
                        p + front * 0.034,
                        p + right * 0.13,
                        p - front * 0.034,
                    ],
                    Y,
                    0x655838,
                    GOLD,
                );
            }
        }
        for (depth, width) in [(-0.07, 0.013), (0.07, 0.02)] {
            let p = edge + Z.offset(heading) * depth;
            m.box_axes(
                p - Y * 0.0005,
                right * 28.10,
                Y * 0.001,
                Z.offset(heading) * width,
                0x66562e,
                GOLD,
            );
        }
        for i in [-1., 1.] {
            let base = Z.offset(heading) * 15.30 + right * (7.8 * i);
            let length = if side == 2 { 11.3 } else { 13.6 };
            m.box_axes(
                base - Y * 0.12,
                right * length,
                Y * 0.28,
                Z.offset(heading) * 0.45,
                0x353933,
                STONE,
            );
        }
    }
}

fn radial(a: f32) -> V {
    V(a.cos(), 0., a.sin())
}

fn gold_line(m: &mut Mesh, steps: usize, point: impl Fn(f32) -> V, width: f32, colour: u32) {
    let sample = |i: usize| {
        let a = TAU * i as f32 / steps as f32;
        let p = point(a);
        let edge = (point(a + 0.015) - point(a - 0.015)).unit().cross(Y) * (width * 0.5);
        [p + edge, p - edge]
    };
    for i in 0..steps {
        let [a, b] = sample(i);
        let [c, d] = sample(i + 1);
        m.quad([a, b, d, c], Y, colour, GOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn court_keeps_the_fight_clear_and_static_mesh_bounded() {
        let mesh = court();
        assert!(mesh.draws.is_empty() && mesh.lights.is_empty() && mesh.sources.is_empty());
        assert!(mesh.data.len() <= 20 * 1024 * 1024);
        let (triangles, tail) = mesh.data.as_chunks::<120>();
        assert!(tail.is_empty());
        assert!((10_000..=180_000).contains(&triangles.len()));
        let mut floor = 0;
        for tri in triangles {
            let vertices: [V; 3] = std::array::from_fn(|i| {
                let vertex = &tri[40 * i..40 * (i + 1)];
                let f = |j: usize| f32::from_ne_bytes(vertex[j..j + 4].try_into().unwrap());
                assert!((0..40).step_by(4).all(|j| f(j).is_finite()));
                assert!(!matches!(f(36), 40. | 41.), "trail material on the court");
                V(f(0), f(4), f(8))
            });
            assert!(vertices.iter().all(|v| v.0.hypot(v.2) <= 130.));
            // Triangle bounds also catch long rails or awnings over the combat square.
            if vertices.iter().any(|v| v.1 > 0.001) {
                assert!(
                    vertices.iter().all(|v| v.0 <= -15.)
                        || vertices.iter().all(|v| v.0 >= 15.)
                        || vertices.iter().all(|v| v.2 <= -15.)
                        || vertices.iter().all(|v| v.2 >= 15.),
                    "raised court obstruction: {vertices:?}",
                );
            }
            floor += usize::from(vertices.iter().all(|v| v.1 == -0.002));
        }
        assert!(floor >= 90);
    }
}
