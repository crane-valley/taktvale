use super::*;
use std::collections::HashMap;

pub(super) fn partition(faces: Vec<Face>, vertices: &[Sample], limit: usize) -> Vec<Vec<Face>> {
    fn split(mut group: Vec<Face>, vertices: &[Sample], limit: usize, out: &mut Vec<Vec<Face>>) {
        if group.len() <= limit {
            out.push(group);
            return;
        }
        let centroid = |f: &Face| {
            let [a, b, c] = f.map(|i| vertices[i as usize].p);
            (a + b + c).array()
        };
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for f in &group {
            for (k, x) in centroid(f).into_iter().enumerate() {
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
            }
        }
        let span = |k: usize| hi[k] - lo[k];
        let axis = (0..3).max_by(|&a, &b| span(a).total_cmp(&span(b))).unwrap();
        let mid = group.len() / 2;
        group.select_nth_unstable_by(mid, |a, b| {
            centroid(a)[axis]
                .total_cmp(&centroid(b)[axis])
                .then(a.cmp(b))
        });
        let rest = group.split_off(mid);
        split(group, vertices, limit, out);
        split(rest, vertices, limit, out);
    }
    let mut out = vec![];
    split(faces, vertices, limit, &mut out);
    out
}

// A third face on a non-manifold edge can be in a different cluster.
// In that case a purely local edge count could report a closed surface.
pub(super) fn shared_vertices(chunks: &[Vec<Face>], count: usize) -> Vec<bool> {
    let mut owner = vec![usize::MAX; count];
    let mut shared = vec![false; count];
    for (i, faces) in chunks.iter().enumerate() {
        for &vertex in faces.iter().flatten() {
            let j = vertex as usize;
            shared[j] |= owner[j] != usize::MAX && owner[j] != i;
            owner[j] = i;
        }
    }
    shared
}
fn normal(f: Face, p: &[V]) -> V {
    let [a, b, c] = f.map(|v| p[v as usize]);
    (b - a).cross(c - a)
}

fn edges(f: Face) -> [(u32, u32); 3] {
    let [a, b, c] = f;
    [(a, b), (b, c), (c, a)]
}

// Keep every vertex on a cut, crease or non-manifold edge. Adjacent
// patches may then select their own levels in any order.
fn boundary(faces: &[Face], p: &[V]) -> (Vec<(u32, u32)>, Vec<bool>) {
    let mut edges_with_faces = Vec::with_capacity(3 * faces.len());
    for (i, &f) in faces.iter().enumerate() {
        for (a, b) in edges(f) {
            edges_with_faces.push((a.min(b), a.max(b), a < b, i));
        }
    }
    edges_with_faces.sort_unstable();
    let mut locked = vec![false; p.len()];
    let mut border = vec![];
    for e in edges_with_faces.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
        let (a, b, _, _) = e[0];
        if e.len() != 2 || e[0].2 == e[1].2 {
            border.extend(e.iter().map(|v| if v.2 { (a, b) } else { (b, a) }));
        } else {
            let u = normal(faces[e[0].3], p);
            let v = normal(faces[e[1].3], p);
            if u.dot(v) > 0.57 * u.length() * v.length() {
                continue;
            }
        }
        locked[a as usize] = true;
        locked[b as usize] = true;
    }
    (border, locked)
}

#[derive(Clone, Copy, Default)]
struct Metric([f64; 10]);

impl Metric {
    fn plane(p: V, n: V) -> Self {
        let [x, y, z] = n.array().map(f64::from);
        let [a, b, c] = p.array().map(f64::from);
        let d = -(x * a + y * b + z * c);
        Self([
            x * x,
            x * y,
            x * z,
            x * d,
            y * y,
            y * z,
            y * d,
            z * z,
            z * d,
            d * d,
        ])
    }
    fn add(&mut self, extra: Self) {
        for (a, b) in self.0.iter_mut().zip(extra.0) {
            *a += b;
        }
    }
    fn at(self, p: V) -> f64 {
        let [x, y, z] = p.array().map(f64::from);
        let [xx, xy, xz, xw, yy, yz, yw, zz, zw, ww] = self.0;
        (x * x * xx
            + y * y * yy
            + z * z * zz
            + ww
            + 2. * (x * (y * xy + z * xz + xw) + y * (z * yz + yw) + z * zw))
            .max(0.)
    }
}

#[derive(Default)]
struct Star {
    incident: Vec<usize>,
    neighbours: Vec<u32>,
}
struct Piece {
    faces: Vec<Face>,
    positions: Vec<V>,
    locked: Vec<bool>,
    weights: Vec<Metric>,
    representative: Vec<u32>,
    radius: Vec<f32>,
}
impl Piece {
    fn valid(&self, stars: &[Star], from: u32, to: u32) -> bool {
        let src = &stars[from as usize];
        let dst = &stars[to as usize];
        if src
            .neighbours
            .iter()
            .filter(|v| dst.neighbours.contains(v))
            .count()
            != 2
        {
            return false;
        }
        let mut removed = 0;
        for &i in &src.incident {
            let f = self.faces[i];
            if f.contains(&to) {
                removed += 1;
                continue;
            }
            let next = f.map(|v| if v == from { to } else { v });
            let before = normal(f, &self.positions);
            let after = normal(next, &self.positions);
            if after.dot(after) < 1e-20
                || before.dot(after) <= 0.42 * before.length() * after.length()
            {
                return false;
            }
            if dst
                .incident
                .iter()
                .any(|&j| self.faces[j].iter().all(|p| next.contains(p)))
            {
                return false;
            }
        }
        removed == 2
    }
    fn reduce(&mut self, target: usize, limit: f32) {
        for _ in 0..32 {
            if self.faces.len() <= target + 1 {
                return;
            }
            let mut stars: Vec<_> = (0..self.positions.len()).map(|_| Star::default()).collect();
            for (i, &f) in self.faces.iter().enumerate() {
                for (a, b) in edges(f) {
                    let star = &mut stars[a as usize];
                    star.incident.push(i);
                    star.neighbours.push(b);
                }
            }
            let mut choices = Vec::new();
            let skip = |i: u32| self.locked[i as usize] || stars[i as usize].incident.len() > 32;
            for (i, s) in stars.iter().enumerate() {
                if skip(i as u32) {
                    continue;
                }
                for &j in &s.neighbours {
                    if j as usize <= i || skip(j) {
                        continue;
                    }
                    let a = self.positions[i];
                    let b = self.positions[j as usize];
                    let mut q = self.weights[i];
                    q.add(self.weights[j as usize]);
                    let length = (a - b).length();
                    let keep_a = if self.radius[j as usize] + length <= limit {
                        q.at(a)
                    } else {
                        f64::INFINITY
                    };
                    let keep_b = if self.radius[i] + length <= limit {
                        q.at(b)
                    } else {
                        f64::INFINITY
                    };
                    if !keep_a.min(keep_b).is_finite() {
                        continue;
                    }
                    let price = keep_a.min(keep_b) + 0.001 * f64::from((a - b).dot(a - b));
                    let (from, to) = if keep_a <= keep_b {
                        (j, i as u32)
                    } else {
                        (i as u32, j)
                    };
                    choices.push((price, from, to));
                }
            }
            choices.sort_unstable_by(|a, b| {
                a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))
            });
            let mut taken = vec![false; stars.len()];
            let mut remap: Vec<_> = (0..stars.len() as u32).collect();
            let mut remaining = self.faces.len();
            for (_, from, to) in choices {
                if remaining <= target + 1 {
                    break;
                }
                if taken[from as usize] || taken[to as usize] || !self.valid(&stars, from, to) {
                    continue;
                }
                for v in [from, to] {
                    for &i in &stars[v as usize].incident {
                        for x in self.faces[i] {
                            taken[x as usize] = true;
                        }
                    }
                }
                let q = self.weights[from as usize];
                self.weights[to as usize].add(q);
                // Carry a conservative radius for all vertices previously
                // collapsed into the moving endpoint, including earlier passes.
                let shift = (self.positions[from as usize] - self.positions[to as usize]).length();
                self.radius[to as usize] =
                    self.radius[to as usize].max(self.radius[from as usize] + shift);
                remap[from as usize] = to;
                remaining -= 2;
            }
            if remaining == self.faces.len() {
                return;
            }
            for v in &mut self.representative {
                *v = remap[*v as usize];
            }
            self.faces.retain_mut(|f| {
                *f = f.map(|v| remap[v as usize]);
                let [a, b, c] = *f;
                a != b && b != c && c != a
            });
            debug_assert_eq!(remaining, self.faces.len());
        }
    }
    fn level(&self, global: &[u32]) -> (Vec<Face>, f32) {
        let triangles = self
            .faces
            .iter()
            .map(|f| f.map(|i| global[i as usize]))
            .collect();
        let displacement = self
            .representative
            .iter()
            .enumerate()
            .map(|(i, &id)| (self.positions[i] - self.positions[id as usize]).length())
            .fold(0f32, f32::max);
        (triangles, displacement)
    }
}

pub(super) fn simplify(
    fine: Vec<Face>,
    vertices: &[Sample],
    shared: &[bool],
    limits: [f32; 2],
) -> Result<Levels> {
    let mut ids = HashMap::new();
    let mut global = vec![];
    let faces: Vec<Face> = fine
        .iter()
        .map(|face| {
            face.map(|x| {
                *ids.entry(x).or_insert_with(|| {
                    let i = global.len() as u32;
                    global.push(x);
                    i
                })
            })
        })
        .collect();
    let positions: Vec<_> = global.iter().map(|&i| vertices[i as usize].p).collect();
    let (border, mut locked) = boundary(&faces, &positions);
    for (&id, flag) in global.iter().zip(&mut locked) {
        *flag |= shared[id as usize];
    }
    let mut weights = vec![Metric::default(); positions.len()];
    for &f in &faces {
        let n = normal(f, &positions);
        let q = Metric::plane(positions[f[0] as usize], n * (1. / n.length()));
        for v in f {
            weights[v as usize].add(q);
        }
    }
    let representative = (0..global.len() as u32).collect();
    let mut piece = Piece {
        faces,
        positions,
        locked,
        weights,
        representative,
        radius: vec![0.; global.len()],
    };
    let mut next = |target, limit| -> Result<_> {
        piece.reduce(target, limit);
        ensure!(
            !piece.faces.is_empty() && boundary(&piece.faces, &piece.positions).0 == border,
            "A cluster changed a shared edge"
        );
        Ok(piece.level(&global))
    };
    let (middle, e1) = next((fine.len() / 2).max(4), limits[1])?;
    let (base, e0) = next((fine.len() / 6).max(4), limits[0])?;
    Ok(Levels {
        base,
        middle,
        fine,
        error: [e0, e1],
    })
}
