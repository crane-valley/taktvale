use crate::{math::*, mesh::Mesh};
use std::f32::consts::TAU;

fn sample(x: i32, y: i32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841);
    v = (v ^ (v >> 15)).wrapping_mul(0x7feb352d);
    v = (v ^ (v >> 16)).wrapping_mul(0x846ca68b);
    ((v ^ (v >> 16)) >> 8) as f32 / 16777216.
}

fn noise(p: V) -> f32 {
    let x = p.0.floor() as i32;
    let y = p.2.floor() as i32;
    let t = p.0 - x as f32;
    let u = p.2 - y as f32;
    let r = t * t * (3. - 2. * t);
    let s = u * u * (3. - 2. * u);
    let row = |k| sample(x, k) * (1. - r) + sample(x + 1, k) * r;
    row(y) * (1. - s) + row(y + 1) * s
}

type Sample = (V, V, V);

// Only interior centroids move. The parent edges remain bit-identical at every level.
fn facet(m: &mut Mesh, vertices: [Sample; 3], kind: f32, depth: u8, amplitude: f32) {
    if depth == 0 {
        for (p, n, c) in vertices {
            m.vertex(p, n, c, kind);
        }
        return;
    }
    let [a, b, c] = vertices;
    let n = (a.1 + b.1 + c.1).unit();
    let centre = (a.0 + b.0 + c.0) * (1. / 3.);
    let v = noise(
        (centre + X * centre.1 * 0.306 + Z * centre.1 * 0.573) * (1.071 / amplitude.max(0.17)),
    ) * 2.
        - 1.;
    let point = centre + n * v * amplitude;
    let mut raised = (b.0 - a.0).cross(c.0 - a.0).unit();
    if raised.dot(n) < 0. {
        raised = -raised;
    }
    let normal = n.blend(raised, 0.59).unit();
    let tint = (a.2 + b.2 + c.2) * ((1. + v * 0.193) / 3.);
    let p = (point, normal, tint);
    for child in [[a, b, p], [b, c, p], [c, a, p]] {
        facet(m, child, kind, depth - 1, amplitude * 0.30);
    }
}

const SECTORS: usize = 390;
const ROWS: usize = 31;

struct Highlands {
    rows: Vec<Vec<V>>,
    focus: V,
    size: V,
}

impl Highlands {
    fn new(focus: V, size: V) -> Self {
        let local = |j: usize, k: usize| {
            let d = Z.offset((k % SECTORS) as f32 * TAU / SECTORS as f32);
            let p = d * (64. + j as f32 * 4.);
            let q = p + X * ((noise(p * 0.043) - 0.5) * 12.6) + Z * ((noise(p * 0.071) - 0.5) * 7.);
            let mut height = 0.;
            let mut freq = 0.019;
            let mut amp = 1.;
            for _ in 0..5 {
                let edge = 1. - (noise(q * freq) * 2. - 1.).abs();
                height += amp * edge * edge;
                freq *= 2.11;
                amp *= 0.51;
            }
            let highland = 0.31 + noise(d * 4.49) * 0.90;
            let level = ((j as f32 - 1.) * 0.077).clamp(0., 1.);
            let h = (height * 0.757 + 0.106) * level * (14. + j as f32 * 1.11) * highland;
            let foot = if j == 0 { -3. } else { 0. };
            p + Y * (h + foot - 10.)
        };
        let rows: Vec<Vec<_>> = (0..=ROWS)
            .map(|i| (0..SECTORS).map(|k| local(i, k)).collect())
            .collect();
        Self { rows, focus, size }
    }
    fn patches(&self) -> impl Iterator<Item = [usize; 2]> {
        (0..ROWS)
            .step_by(8)
            .flat_map(|i| (0..SECTORS).step_by(10).map(move |sector| [i, sector]))
    }
    fn emit(&self, m: &mut Mesh, [i, sector]: [usize; 2], depth: u8, material: f32) {
        let rows = &self.rows;
        let V(wide, tall, deep) = self.size;
        let vertex = |j: usize, k: usize| {
            let k = k % SECTORS;
            let v = rows[j][k];
            let a = rows[(j + 1).min(ROWS)][k] - rows[j.saturating_sub(1)][k];
            let b = rows[j][(k + 1) % SECTORS] - rows[j][(k + SECTORS - 1) % SECTORS];
            let n = a.cross(b).unit();
            let tree = V::rgb(0x2d6460).blend(V::rgb(0x567451), noise(v * 0.22));
            let rock = V::rgb(0x546176).blend(V::rgb(0x99a698), noise(v * 0.34));
            let c = tree.blend(
                rock,
                ((v.1 - 0.5) * 0.125 + 1.14 * (0.65 - n.1)).clamp(0., 1.),
            );
            let snow = ((v.1 + noise(v * 0.22) * 9. + 9.2 * n.1 - 28.) * 0.37).clamp(0., 1.);
            let at = self.focus + V(v.0 * wide, v.1 * tall, v.2 * deep);
            (at, n, c.blend(V::rgb(0xfffafa), snow))
        };
        for j in i..(i + 8).min(ROWS) {
            for k in sector..(sector + 10).min(SECTORS) {
                let a = vertex(j, k);
                let b = vertex(j + 1, k);
                let c = vertex(j + 1, k + 1);
                let d = vertex(j, k + 1);
                for triangle in [[a, b, c], [a, c, d]] {
                    facet(m, triangle, material, depth, 0.86);
                }
            }
        }
    }
}

fn raise(m: &mut Mesh, range: Highlands, material: f32, lean: bool) {
    for patch in range.patches() {
        range.emit(m, patch, u8::from(!lean), material)
    }
}

pub fn mountains(m: &mut Mesh, focus: V, lean: bool) {
    raise(m, Highlands::new(focus, V(1., 1., 1.)), 9., lean)
}

pub fn horizon(m: &mut Mesh, lean: bool) {
    raise(
        m,
        Highlands::new(V::default(), V(1.38, 1.28, 1.38)),
        27.,
        lean,
    )
}
