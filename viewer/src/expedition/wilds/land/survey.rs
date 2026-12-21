use super::*;

type Face = [V; 3];

#[derive(Default)]
pub(in crate::wilds) struct Survey {
    terrain: Vec<Face>,
    crowns: Vec<(V, V)>,
}

fn hits([a, b, c]: Face, eye: V, ray: V) -> bool {
    let e = b - a;
    let f = c - a;
    let p = ray.cross(f);
    let det = e.dot(p);
    if det.abs() < 0.00001 {
        return false;
    }
    let delta = eye - a;
    let u = delta.dot(p) / det;
    if !(0.0..=1.).contains(&u) {
        return false;
    }
    let q = delta.cross(e);
    let v = ray.dot(q) / det;
    if v < 0. || u + v > 1. {
        return false;
    }
    let t = f.dot(q) / det;
    (0.001..0.996).contains(&t)
}

impl Survey {
    pub(in crate::wilds) fn gather(&mut self, c: Chart, subject: V) {
        self.terrain.clear();
        self.crowns.clear();
        let range = |v: f32| {
            ((v - 14.) / STEP as f32).floor() as i32..=((v + 14.) / STEP as f32).floor() as i32
        };
        for i in range(subject.0) {
            for j in range(subject.2) {
                let m = c.ground_page([i, j]);
                self.crowns
                    .extend(m.plants.iter().filter_map(|p| p.crown()));
                for tri in m.data.as_chunks::<120>().0 {
                    let v = |i: usize| f32::from_ne_bytes(tri[i..i + 4].try_into().unwrap());
                    let kind = v(36);
                    if kind == WATER {
                        continue;
                    }
                    let face = std::array::from_fn(|k| {
                        let a = k * 40;
                        V(v(a), v(a + 4), v(a + 8))
                    });
                    let [a, b, c] = face.map(|p: V| p - subject);
                    if [X, -X, Z, -Z]
                        .into_iter()
                        .any(|n| a.dot(n).min(b.dot(n)).min(c.dot(n)) > 8.)
                    {
                        continue;
                    }
                    self.terrain.push(face);
                }
            }
        }
    }
    pub(in crate::wilds) fn blocked(&self, eye: V, target: V) -> bool {
        self.terrain.iter().any(|&f| hits(f, eye, target - eye))
            || self.crowns.iter().any(|&(p, axes)| {
                let local = |v: V| V(v.0 / axes.0, v.1 / axes.1, v.2 / axes.2);
                let a = local(eye - p);
                let ray = local(target - eye);
                let u = (-a.dot(ray) / ray.dot(ray).max(1e-8)).clamp(0., 1.);
                let near = a + ray * u;
                near.dot(near) <= 1.
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn obstruction_is_two_sided_and_limited_to_the_segment() {
        let face = [X, Y, -X];
        let eye = Z + Y * 0.2;
        assert!(hits(face, eye, -Z * 2.));
        assert!(hits(face, eye - Z * 2., Z * 2.));
        assert!(!hits(face, eye, -Z * 0.95));
        assert!(!hits(face, eye + X * 2., -Z * 2.));
    }
}
