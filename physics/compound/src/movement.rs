//! Axis-ordered motion relative to a frozen pose. Deliberately separate from
//! ground support, step climbing and the host's policy for a crushed player.
use crate::geometry::{SIZE, add, bounded};
use crate::world::displaced;
use crate::{Channel, Key, Point, Probe, Result, WORLD_LIMIT, World, coords};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Walk {
    pub feet: Point,
    pub radius: i64,
    pub height: i64,
    pub delta: Point,
    #[serde(default)]
    pub escape: i64,
}

impl Walk {
    pub fn capsule(self) -> Result<Probe> {
        if !coords::valid(self.feet)
            || !(1..=SIZE / 2).contains(&self.radius)
            || !(2 * self.radius..=SIZE).contains(&self.height)
            || !bounded(self.delta, SIZE)
            || !(0..=SIZE).contains(&self.escape)
        {
            return Err("invalid character or movement budget".into());
        }
        let a = add(self.feet, [0, self.radius, 0]);
        let b = add(self.feet, [0, self.height - self.radius, 0]);
        Ok(Probe {
            channel: Channel::Movement,
            a,
            b,
            radius: self.radius,
            delta: [0; 3],
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Stop {
    pub axis: usize,
    pub blockers: Vec<Key>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Travel {
    pub feet: Point,
    pub push: Point,
    pub applied: Point,
    pub initial: Vec<Key>,
    pub stops: Vec<Stop>,
    pub trapped: bool,
}

impl World {
    pub fn walk(&self, request: Walk) -> Result<Travel> {
        let mut p = request.capsule()?;
        let initial = self.blockers(p)?;
        let mut out = Travel {
            feet: request.feet,
            push: [0; 3],
            applied: [0; 3],
            initial,
            stops: vec![],
            trapped: false,
        };
        if !out.initial.is_empty() {
            let Some(push) = self.escape(p, request.escape, &out.initial)? else {
                out.trapped = true;
                return Ok(out);
            };
            out.push = push;
            out.feet = add(out.feet, push);
            p = displaced(p, push);
        }
        for axis in [0, 2, 1] {
            let target = request.delta[axis];
            if target == 0 {
                continue;
            }
            let delta = |d| {
                let mut v = [0; 3];
                v[axis] = target.signum() * d;
                v
            };
            let hits = |d| {
                self.blockers(Probe {
                    delta: delta(d),
                    ..p
                })
            };
            let mut hi = target.abs();
            let mut first = hits(hi)?;
            let mut lo = 0;
            if first.is_empty() {
                lo = hi;
            } else {
                // Every longer sweep contains every shorter prefix, even after
                // crossing the entire obstacle and ending in empty space.
                while lo + 1 < hi {
                    let m = (lo + hi) / 2;
                    let keys = hits(m)?;
                    if keys.is_empty() {
                        lo = m;
                    } else {
                        hi = m;
                        first = keys;
                    }
                }
                out.stops.push(Stop {
                    axis,
                    blockers: first,
                });
            }
            p = displaced(p, delta(lo));
            out.feet = add(out.feet, delta(lo));
            out.applied[axis] = delta(lo)[axis];
        }
        Ok(out)
    }

    fn escape(&self, p: Probe, budget: i64, initial: &[Key]) -> Result<Option<Point>> {
        let mut best = None;
        let mut shortest = budget * budget + 1;
        for (x, z) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let offset = |d| [x * d, 0, z * d];
            let mut limit = if x == 0 || z == 0 {
                budget
            } else {
                (budget * budget / 2).isqrt()
            };
            for (i, sign) in [(0, x), (2, z)] {
                if sign > 0 {
                    limit = limit.min(WORLD_LIMIT - 1 - p.radius - p.a[i]);
                }
                if sign < 0 {
                    limit = limit.min(p.a[i] - p.radius + WORLD_LIMIT);
                }
            }
            if limit <= 0 {
                continue;
            }
            // Each initial convex blocker occupies one interval along this ray.
            // Their union starts at zero, so the first clear offset is monotone.
            let blocked = |d| -> Result<bool> {
                let test = displaced(p, offset(d));
                for key in initial {
                    if self.blocked(key, test)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            if blocked(limit)? {
                continue;
            }
            let (mut lo, mut hi) = (0, limit);
            while lo + 1 < hi {
                let m = (lo + hi) / 2;
                if blocked(m)? {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            let push = offset(hi);
            let dist = push[0] * push[0] + push[2] * push[2];
            if dist >= shortest {
                continue;
            }
            let sweep = self.blockers(Probe { delta: push, ..p })?;
            if sweep.iter().any(|k| initial.binary_search(k).is_err()) {
                continue;
            }
            shortest = dist;
            best = Some(push);
        }
        Ok(best)
    }
}
