//! Squared distances between a convex core and a swept segment, plus their radii.
//! Only test overlapping bounds of width <=64 m each. A difference is at most
//! 2^19. A scalar triple product is below 2^60, so its square fits in i128.
mod ray;
use crate::{Point, Result};
use serde::Serialize;
use std::array::from_fn;

pub(crate) const SIZE: i64 = 1 << 16;
pub(crate) const MAX_HULL: usize = 12;

pub(crate) fn bounded(p: Point, bound: i64) -> bool {
    p.into_iter().all(|x| (-bound..=bound).contains(&x))
}

pub(crate) fn add(a: Point, b: Point) -> Point {
    from_fn(|i| a[i] + b[i])
}

pub(crate) fn sub(a: Point, b: Point) -> Point {
    from_fn(|i| a[i] - b[i])
}

type V = [i128; 3];

fn diff(a: Point, b: Point) -> V {
    sub(a, b).map(i128::from)
}

fn dot(a: V, b: V) -> i128 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn square(a: V) -> i128 {
    dot(a, a)
}

fn cross([a, b, c]: V, [d, e, f]: V) -> V {
    [b * f - c * e, c * d - a * f, a * e - b * d]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    pub(crate) fn merge(self, other: Self) -> Self {
        Self {
            min: from_fn(|i| self.min[i].min(other.min[i])),
            max: from_fn(|i| self.max[i].max(other.max[i])),
        }
    }

    pub(crate) fn touches(self, other: Self) -> bool {
        (0..3).all(|i| self.min[i] <= other.max[i] && other.min[i] <= self.max[i])
    }
}

// Integer radii only need the whole part of d² and whether the remainder is zero.
// Keeping that bit distinguishes exact contact from a sub-unit gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Distance(i128, bool);

impl Distance {
    fn ratio(n: i128, d: i128) -> Self {
        Self(n / d, n % d != 0)
    }
    pub(crate) fn intersects(self, radius: i64, include_touch: bool) -> bool {
        let at = Self(i128::from(radius).pow(2), false);
        self < at || (include_touch && self == at)
    }
    pub(crate) fn floor(self) -> i64 {
        self.0.isqrt() as i64
    }
    pub(crate) fn tangent(self, radius: i64) -> bool {
        self == Self(i128::from(radius).pow(2), false)
    }
}

#[derive(Clone, Copy, Debug)]
struct Face {
    abc: [Point; 3],
    normal: V,
}

impl Face {
    fn side(&self, p: Point) -> i128 {
        dot(self.normal, diff(p, self.abc[0]))
    }
    fn projection(&self, p: Point) -> Option<Distance> {
        for i in 0..3 {
            let a = self.abc[i];
            let b = self.abc[(i + 1) % 3];
            if dot(cross(diff(b, a), diff(p, a)), self.normal) < 0 {
                return None;
            }
        }
        Some(Distance::ratio(self.side(p).pow(2), square(self.normal)))
    }
    fn pierced(&self, [p, q]: [Point; 2]) -> bool {
        let a = self.side(p);
        let b = self.side(q);
        if (a >= 0 && b >= 0) || (a <= 0 && b <= 0) {
            // Endpoint and coplanar contacts are covered by the distance checks.
            return false;
        }
        let ray = diff(q, p);
        let side: [i128; 3] = from_fn(|i| {
            dot(
                ray,
                cross(diff(self.abc[i], p), diff(self.abc[(i + 1) % 3], p)),
            )
        });
        side.iter().all(|s| *s <= 0) || side.iter().all(|s| *s >= 0)
    }
}

fn point_edge(p: Point, [a, b]: [Point; 2]) -> Option<Distance> {
    let (axis, pa) = (diff(b, a), diff(p, a));
    let len = square(axis);
    if !(1..len).contains(&dot(pa, axis)) {
        return None;
    }
    Some(Distance::ratio(square(cross(pa, axis)), len))
}

fn edge_edge([a, b]: [Point; 2], [c, d]: [Point; 2]) -> Option<Distance> {
    let (x, y, v) = (diff(b, a), diff(d, c), diff(c, a));
    let n = cross(x, y);
    let len = square(n);
    // Parallel segments and clamped endpoints reduce to point/edge pairs.
    if !(1..len).contains(&dot(cross(v, y), n)) || !(1..len).contains(&dot(cross(v, x), n)) {
        return None;
    }
    Some(Distance::ratio(dot(v, n).pow(2), len))
}

#[derive(Debug)]
pub(crate) struct Core {
    pub(crate) points: Vec<Point>,
    edges: Vec<[Point; 2]>,
    faces: Vec<Face>,
    solid: bool,
}

impl Core {
    pub(crate) fn bounds(&self, r: i64) -> Bounds {
        self.points
            .iter()
            .map(|p| Bounds {
                min: p.map(|x| x - r),
                max: p.map(|x| x + r),
            })
            .reduce(Bounds::merge)
            .expect("non-empty core")
    }

    pub(crate) fn sweep(a: Point, b: Point, delta: Point) -> Self {
        let c = add(b, delta);
        let d = add(a, delta);
        let normal = cross(diff(b, a), delta.map(i128::from));
        if normal == [0; 3] {
            let mut points = [a, b, c, d];
            points.sort_unstable();
            let (lo, hi) = (points[0], points[3]);
            let (points, edges) = if lo == hi {
                (vec![lo], vec![])
            } else {
                (vec![lo, hi], vec![[lo, hi]])
            };
            return Self {
                points,
                edges,
                faces: vec![],
                solid: false,
            };
        }
        Self {
            points: vec![a, b, c, d],
            edges: vec![[a, b], [b, c], [c, d], [d, a]],
            faces: vec![
                Face {
                    abc: [a, b, c],
                    normal,
                },
                Face {
                    abc: [a, c, d],
                    normal,
                },
            ],
            solid: false,
        }
    }

    /// For small hulls all supporting triples cover the boundary. Extra diagonals
    /// on a coplanar face belong to the solid and cannot create exterior hits.
    pub(crate) fn convex(mut points: Vec<Point>) -> Result<Self> {
        if !(4..=MAX_HULL).contains(&points.len())
            || points
                .iter()
                .any(|p| !crate::coords::valid(*p) || !bounded(sub(*p, points[0]), crate::REGION))
        {
            return Err("expected 4 to 12 bounded hull points".into());
        }
        points.sort_unstable();
        if points.windows(2).any(|p| p[0] == p[1]) {
            return Err("duplicate or collapsed hull vertices".into());
        }
        let mut faces = Vec::new();
        let mut links = [[false; MAX_HULL]; MAX_HULL];
        for i in 0..points.len() {
            let a = points[i];
            for j in i + 1..points.len() {
                let b = points[j];
                for k in j + 1..points.len() {
                    let c = points[k];
                    let n = cross(diff(b, a), diff(c, a));
                    if n == [0; 3] {
                        continue;
                    }
                    let mut pos = false;
                    let mut neg = false;
                    for p in &points {
                        let side = dot(n, diff(*p, a));
                        pos |= side > 0;
                        neg |= side < 0;
                        if pos && neg {
                            break;
                        }
                    }
                    if pos == neg {
                        continue;
                    }
                    faces.push(if pos {
                        Face {
                            abc: [a, c, b],
                            normal: n.map(|x| -x),
                        }
                    } else {
                        Face {
                            abc: [a, b, c],
                            normal: n,
                        }
                    });
                    links[i][j] = true;
                    links[i][k] = true;
                    links[j][k] = true;
                }
            }
        }
        if faces.is_empty() {
            return Err("hull has zero volume".into());
        }
        let mut edges = vec![];
        for (i, row) in links.iter().enumerate() {
            for (j, present) in row.iter().enumerate() {
                if *present {
                    edges.push([points[i], points[j]]);
                }
            }
        }
        Ok(Self {
            points,
            edges,
            faces,
            solid: true,
        })
    }

    pub(crate) fn distance(&self, q: &Self) -> Distance {
        debug_assert!(!q.solid);
        if self.solid && self.faces.iter().all(|f| f.side(q.points[0]) <= 0) {
            return Distance(0, false);
        }
        let mut best = Distance(i128::MAX, false);
        for a in &self.points {
            for b in &q.points {
                best = best.min(Distance(square(diff(*a, *b)), false));
            }
        }
        for (left, right) in [(self, q), (q, self)] {
            for f in &left.faces {
                for e in &right.edges {
                    if f.pierced(*e) {
                        return Distance(0, false);
                    }
                }
                for p in &right.points {
                    if let Some(d) = f.projection(*p) {
                        best = best.min(d);
                    }
                }
            }
            for e in &left.edges {
                for p in &right.points {
                    if let Some(d) = point_edge(*p, *e) {
                        best = best.min(d);
                    }
                }
            }
        }
        for x in &self.edges {
            for y in &q.edges {
                if let Some(d) = edge_edge(*x, *y) {
                    best = best.min(d);
                }
            }
        }
        best
    }
}
