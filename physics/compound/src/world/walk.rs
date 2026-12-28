//! Strict movement tests against a frozen pose. The public query also reports
//! tangency and distances, so it keeps the general convex path.
use super::{Bound, Probe};
use crate::geometry::Core;
use crate::{Bounds, Point, Result};
use std::array::from_fn;

pub(super) struct Sweep {
    probe: Probe,
    pub(super) bounds: Bounds,
    core: Option<Core>,
}

impl Sweep {
    pub(super) fn new(probe: Probe) -> Result<Self> {
        probe.validate()?;
        let Probe {
            a,
            b,
            delta,
            radius,
            ..
        } = probe;
        let bounds = Bounds {
            min: from_fn(|i| a[i].min(b[i]) + delta[i].min(0) - radius),
            max: from_fn(|i| a[i].max(b[i]) + delta[i].max(0) + radius),
        };
        // Reject a sweep outside world or span limits even with no candidates.
        bounds.cell_range()?;
        Ok(Self {
            probe,
            bounds,
            core: None,
        })
    }

    pub(super) fn blocks(&mut self, shape: &Bound) -> bool {
        if !self.bounds.touches(shape.bounds) {
            return false;
        }
        let p = self.probe;
        let sum = shape.radius + p.radius;
        if let Some(hit) = upright(p, &shape.core.points, sum) {
            return hit;
        }
        let core = self
            .core
            .get_or_insert_with(|| Core::sweep(p.a, p.b, p.delta));
        shape.core.distance(core).intersects(sum, false)
    }
}

// A vertical segment translated horizontally or vertically is a Cartesian
// product of an XZ segment and a Y interval. For a level capsule (or sphere),
// the height gap is independent of both closest points in the plane.
fn upright(p: Probe, points: &[Point], radius: i64) -> Option<bool> {
    let (c, d) = match *points {
        [c] => (c, c),
        [c, d] if c[1] == d[1] => (c, d),
        _ => return None,
    };
    let [dx, dy, dz] = p.delta;
    let [x, y, z] = p.a;
    if x != p.b[0] || z != p.b[2] || (dy != 0 && (dx != 0 || dz != 0)) {
        return None;
    }
    let lo = y.min(p.b[1]) + dy.min(0);
    let hi = y.max(p.b[1]) + dy.max(0);
    let gap = c[1] - c[1].clamp(lo, hi);
    let limit = radius * radius - gap * gap;
    Some(limit > 0 && close([x, z], [x + dx, z + dz], [c[0], c[2]], [d[0], d[2]], limit))
}

type Xz = [i64; 2];

fn sub(a: Xz, b: Xz) -> Xz {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: Xz, b: Xz) -> i64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: Xz, b: Xz) -> i64 {
    a[0] * b[1] - a[1] * b[0]
}

// Touching bounds at most one region wide imply differences at most 2^19.
// Dot and cross fit i64. Widen before squaring or multiplying the threshold.
fn near(p: Xz, a: Xz, b: Xz, limit: i64) -> bool {
    let v = sub(b, a);
    let w = sub(p, a);
    let along = dot(w, v);
    if along <= 0 {
        return dot(w, w) < limit;
    }
    let length = dot(v, v);
    if along >= length {
        let end = sub(p, b);
        return dot(end, end) < limit;
    }
    i128::from(cross(w, v)).pow(2) < i128::from(limit) * i128::from(length)
}

fn straddles(a: Xz, b: Xz, c: Xz, d: Xz) -> bool {
    let v = sub(b, a);
    let x = cross(v, sub(c, a));
    let y = cross(v, sub(d, a));
    (x < 0 && y > 0) || (x > 0 && y < 0)
}

fn close(a: Xz, b: Xz, c: Xz, d: Xz, limit: i64) -> bool {
    if a == b {
        return near(a, c, d, limit);
    }
    if c == d {
        return near(c, a, b, limit);
    }
    // Only a proper crossing can be closer than every endpoint projection.
    near(a, c, d, limit)
        || near(b, c, d, limit)
        || near(c, a, b, limit)
        || near(d, a, b, limit)
        || (straddles(a, b, c, d) && straddles(c, d, a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{SIZE, add};
    use crate::{Channel, REGION, WORLD_LIMIT};

    fn compare(p: Probe, c: Point, d: Point, radius: i64) -> bool {
        let (core, bounds, _) = p.prepare().unwrap();
        assert_eq!(Sweep::new(p).unwrap().bounds, bounds);
        let shape = Core::sweep(c, d, [0; 3]);
        let other = shape.bounds(radius);
        other.cell_range().unwrap();
        let sum = p.radius + radius;
        let overlaps = bounds.touches(other);
        let expected = overlaps && shape.distance(&core).intersects(sum, false);
        if overlaps {
            assert_eq!(
                upright(p, &shape.points, sum),
                Some(expected),
                "{p:?} {c:?} {d:?} {radius}"
            );
        }
        expected
    }

    #[test]
    fn strict_contacts_crossings_and_degenerate_segments() {
        let p = Probe {
            channel: Channel::Movement,
            a: [0, 0, 0],
            b: [0, 5, 0],
            radius: 3,
            delta: [10, 0, 0],
        };
        assert!(compare(p, [5, 2, -10], [5, 2, 10], 1));
        assert!(!compare(p, [5, 9, -10], [5, 9, 10], 1));
        assert!(compare(p, [5, 8, -10], [5, 8, 10], 1));
        assert!(!compare(p, [-4, 8, 0], [-4, 8, 0], 2));
        assert!(compare(p, [-3, 8, 0], [-3, 8, 0], 2));
        assert!(compare(p, [10, 2, 0], [30, 2, 0], 1));
        assert!(!compare(p, [-1, 2, 4], [11, 2, 4], 1));
        assert!(compare(p, [-1, 2, 3], [11, 2, 3], 1));
        // At the region width limit, cross products can overflow when squared as i64.
        let long = Probe {
            delta: [REGION - 6, 0, REGION - 6],
            ..p
        };
        assert!(compare(long, [1, 0, REGION - 1], [REGION - 1, 0, 1], 1));
    }

    #[test]
    fn compare_walk_projections_to_convex_distance_at_world_extremes() {
        let mut seed = 7u32;
        let mut next = |width: i64| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            i64::from(seed) % width
        };
        let mut hits = 0;
        for i in 0..6000 {
            let scale = [1, 256, 2048][i % 3];
            let offset = [0, -REGION, -WORLD_LIMIT + REGION, WORLD_LIMIT - REGION][i % 4];
            let base = [offset; 3];
            let a = add(base, [0, next(17) * scale, 0]);
            let b = add(base, [0, next(21) * scale, 0]);
            let dx = (next(61) - 30) * scale;
            let dz = (next(61) - 30) * scale;
            let delta = match i % 5 {
                0 => [0; 3],
                1 => [dx, 0, 0],
                2 => [0, dz, 0],
                3 => [0, 0, dz],
                _ => [dx, 0, dz],
            };
            let p = Probe {
                channel: Channel::Movement,
                a,
                b,
                delta,
                radius: next(12) * scale + 1,
            };
            let c = add(
                base,
                [
                    (next(53) - 26) * scale,
                    (next(41) - 10) * scale,
                    (next(53) - 26) * scale,
                ],
            );
            let d = if i % 7 == 0 {
                c
            } else {
                add(c, [(next(37) - 18) * scale, 0, (next(37) - 18) * scale])
            };
            hits += usize::from(compare(p, c, d, next(12) * scale + 1));
        }
        assert!((500..5500).contains(&hits));
    }

    #[test]
    fn other_orientations_keep_the_general_test_and_invalid_sweeps_fail_early() {
        let p = Probe {
            b: [0, 5, 0],
            ..Probe::ball(Channel::Movement, [0; 3], 1)
        };
        assert_eq!(upright(p, &[[0; 3], [3, 1, 0]], 2), None);
        assert_eq!(upright(p, &[[0; 3]; 4], 2), None);
        assert_eq!(upright(Probe { b: [1, 1, 0], ..p }, &[[0; 3]], 2), None);
        assert_eq!(
            upright(
                Probe {
                    delta: [1, 1, 0],
                    ..p
                },
                &[[0; 3]],
                2
            ),
            None
        );
        let world = crate::World::default();
        for test in [
            Probe {
                b: [WORLD_LIMIT, 0, 0],
                ..p
            },
            Probe {
                delta: [REGION, 0, 0],
                ..p
            },
            Probe {
                delta: [-REGION - 1, 0, 0],
                ..p
            },
            Probe {
                radius: SIZE + 1,
                ..p
            },
            Probe::ball(Channel::Movement, [-WORLD_LIMIT, 0, 0], 1),
            Probe::ball(Channel::Movement, [WORLD_LIMIT - 1, 0, 0], 1),
        ] {
            assert_eq!(
                world.blockers(test).unwrap_err(),
                world.probe(test).unwrap_err()
            );
        }
    }
}
