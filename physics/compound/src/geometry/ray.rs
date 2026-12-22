//! Solids use rational half-space clipping. Rounded cores use exact prefix
//! intersection. The resulting tick bounds the arrival from above.
use super::{Core, Point, V, cross, diff, dot, square};
use crate::RAY_STEPS;

const N: i128 = RAY_STEPS as i128;

impl Core {
    pub(crate) fn ray_tick(&self, from: Point, to: Point, radius: i64) -> Option<u32> {
        let d = diff(to, from);
        if self.solid {
            // Clipping without rounding the interval catches thin hulls.
            let (mut lo, mut hi) = ((0_i128, 1_i128), (1_i128, 1_i128));
            for f in &self.faces {
                let offset = f.side(from);
                let rate = dot(d, f.normal);
                if rate == 0 {
                    if offset > 0 {
                        return None;
                    }
                } else if rate < 0 {
                    if offset * lo.1 > lo.0 * (-rate) {
                        lo = (offset, -rate);
                    }
                } else if -offset * hi.1 < hi.0 * rate {
                    hi = (-offset, rate);
                }
                if lo.0 * hi.1 > hi.0 * lo.1 {
                    return None;
                }
            }
            return Some(((lo.0 * N + lo.1 - 1) / lo.1) as u32);
        }
        let v = diff(self.points[0], from);
        let axis = diff(*self.points.last().unwrap(), self.points[0]);
        let r = i128::from(radius);
        let contains = |k| {
            let residual = std::array::from_fn(|i| v[i] * N - d[i] * k);
            point_in_capsule(residual, axis, r)
        };
        if contains(0) {
            return Some(0);
        }
        if d == [0; 3] {
            return None;
        }

        // The closest pair on a growing ray prefix is either at an endpoint
        // or at the common perpendicular of the two segment interiors.
        let len = square(d);
        let normal = cross(d, axis);
        let area = square(normal);
        let along = dot(cross(v, axis), normal);
        let across = dot(cross(v, d), normal);
        let triple = dot(v, normal);
        // Axis differences are at most 2^18 and a ray spans at most 2^24.
        // With r <= 2^16 a triple product over 2^62 cannot pass.
        let line_contact = area > 0
            && (0..=area).contains(&along)
            && (0..=area).contains(&across)
            && triple.abs() <= (1_i128 << 62)
            && triple * triple <= r * r * area;
        let cap_contact = |p: V| {
            let t = dot(p, d);
            (t >= 0 && t <= len && square(cross(p, d)) <= r * r * len).then_some(t)
        };
        let a = cap_contact(v);
        let b = cap_contact(std::array::from_fn(|i| v[i] + axis[i]));
        let intersects = |k| {
            (line_contact && along * N <= area * k)
                || a.is_some_and(|t| t * N <= len * k)
                || b.is_some_and(|t| t * N <= len * k)
                || contains(k)
        };
        if !intersects(N) {
            return None;
        }
        let (mut gone, mut found) = (0, N);
        while gone + 1 < found {
            let k = (gone + found) / 2;
            if intersects(k) {
                found = k;
            } else {
                gone = k;
            }
        }
        Some(found as u32)
    }
}

fn point_in_capsule(v: V, axis: V, r: i128) -> bool {
    // Reject a distant endpoint before squaring the scaled cross product.
    if (0..3).any(|i| v[i].abs() > (axis[i].abs() + r) * N) {
        return false;
    }
    let projection = -dot(v, axis);
    let len = square(axis);
    let threshold = (r * N).pow(2);
    if projection <= 0 {
        return square(v) <= threshold;
    }
    if projection >= len * N {
        return square(std::array::from_fn(|i| v[i] + axis[i] * N)) <= threshold;
    }
    square(cross(v, axis)) <= threshold * len
}
