//! Integer height edits for a single sample. Protect the decisions of previous swings.
use taktvale_action::hunt::{Check, Decision};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Band {
    pub lo: i64,
    pub hi: i64,
}

// The simulation adds height directly to Y. X and Z already include aim rounding.
pub(super) fn touching(c: &Check) -> Option<Band> {
    let dy = c.weapon.at[1] - c.hurt.at[1];
    let room = c.threshold_squared - (c.distance_squared - dy * dy);
    if room < 0 {
        return None;
    }
    let span = room.isqrt();
    Some(Band {
        lo: -span - dy,
        hi: span - dy,
    })
}

pub(super) struct Heights {
    allowed: Band,
    misses: Vec<Band>,
    pub checks: usize,
}

impl Heights {
    pub fn new(height: i64) -> Self {
        Self {
            allowed: Band {
                lo: -height,
                hi: 24576 - height,
            },
            misses: Vec::new(),
            checks: 0,
        }
    }

    pub fn keep(&mut self, c: &Check) {
        self.checks += 1;
        let Some(band) = touching(c) else { return };
        if c.result == Decision::Miss {
            if band.lo <= self.allowed.hi && band.hi >= self.allowed.lo {
                self.misses.push(band);
            }
        } else {
            // AlreadyHit also requires an intersection to retain the same decision.
            self.allowed.lo = self.allowed.lo.max(band.lo);
            self.allowed.hi = self.allowed.hi.min(band.hi);
        }
    }

    pub fn nearest(&mut self, target: Band) -> Option<(i64, usize)> {
        let mut lo = self.allowed.lo.max(target.lo);
        let hi = self.allowed.hi.min(target.hi);
        if lo > hi {
            return None;
        }
        self.misses.sort_unstable_by_key(|v| v.lo);
        let mut best: Option<i64> = None;
        let mut count = 0;
        let mut consider = |start: i64, end: i64| {
            if start <= end {
                count += (end - start + 1) as usize;
                let delta = 0_i64.clamp(start, end);
                if best.is_none_or(|v| (delta.abs(), delta) < (v.abs(), v)) {
                    best = Some(delta);
                }
            }
        };
        for gap in &self.misses {
            if gap.lo > hi {
                break;
            }
            consider(lo, gap.lo - 1);
            lo = lo.max(gap.hi + 1);
            if lo > hi {
                break;
            }
        }
        consider(lo, hi);
        best.map(|v| (v, count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::hunt::{ADVERSARY, Hit, Sphere, Zone};

    fn check(dy: i64, x: i64, r: i64, blocked: bool) -> Check {
        let d = dy * dy + x * x;
        Check {
            candidate: Hit {
                attacker: 0,
                target: ADVERSARY,
                start: 1,
                window: 1,
                sample: 2,
                zone: Zone::Crown,
                damage: 8,
            },
            weapon: Sphere {
                at: [x, dy, 0],
                radius: 1,
            },
            hurt: Sphere {
                at: [0; 3],
                radius: r - 1,
            },
            distance_squared: d,
            threshold_squared: r * r,
            result: if d > r * r {
                Decision::Miss
            } else if blocked {
                Decision::AlreadyHit
            } else {
                Decision::Hit
            },
        }
    }

    #[test]
    fn exact_touch_overlapping_exclusions_and_legal_endpoints() {
        assert_eq!(
            touching(&check(4, 3, 5, false)),
            Some(Band { lo: -8, hi: 0 })
        );
        assert_eq!(
            touching(&check(-7, 5, 5, false)),
            Some(Band { lo: 7, hi: 7 })
        );
        assert_eq!(touching(&check(0, 6, 5, false)), None);
        let target = Band { lo: 1, hi: 10 };
        let mut h = Heights::new(24566);
        for y in [-6, -3, -7, -2] {
            h.keep(&check(y, 0, 2.min(-y - 1), false))
        }
        assert_eq!(h.nearest(target), Some((10, 1)));
        assert_eq!(Heights::new(0).nearest(Band { lo: -6, hi: -1 }), None);
        assert_eq!(Heights::new(24576).nearest(target), None);
    }

    #[test]
    fn closest_and_count_match_direct_enumeration_with_prior_checks() {
        for height in [0, 5, 300, 24571, 24576] {
            for shift in -10..=10 {
                let mut heights = Heights::new(height);
                let prior = [
                    check(-4, 3, 4, false),
                    check(8, 1, 3, false),
                    check(shift, 1, 8, true),
                    check(2, 0, 14, false),
                ];
                for v in &prior {
                    heights.keep(v);
                }
                for y in -18..=18 {
                    let wanted = check(y, 3, 7, false);
                    let valid = |v: &Check, delta: i64| {
                        let [x, a, _] = v.weapon.at;
                        x * x + (a + delta).pow(2) <= v.threshold_squared
                    };
                    let mut options: Vec<_> = (-32_i64..=32)
                        .filter(|&d| {
                            (0..=24576).contains(&(d + height))
                                && valid(&wanted, d)
                                && prior
                                    .iter()
                                    .all(|v| valid(v, d) == (v.result != Decision::Miss))
                        })
                        .collect();
                    options.sort_by_key(|d| (d.abs(), *d));
                    let reference = options.first().map(|&d| (d, options.len()));
                    assert_eq!(heights.nearest(touching(&wanted).unwrap()), reference);
                }
            }
        }
    }
}
