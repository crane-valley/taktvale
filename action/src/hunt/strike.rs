use super::*;
use crate::space3::{HEIGHT, RADIUS};

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Sample {
    pub volume: Sphere,
    pub frame: u16,
    pub window: u8,
}
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Zones {
    pub crown: Sphere,
    pub shell: Sphere,
}

fn closest(body: Body, to: Point) -> Sphere {
    let mut at = body.feet().world();
    at[1] = to[1].clamp(at[1] + RADIUS, at[1] + HEIGHT - RADIUS);
    Sphere { at, radius: RADIUS }
}

fn probe(
    candidate: Hit,
    weapon: Sphere,
    hurt: Sphere,
    dodged: bool,
    already: bool,
    trace: &mut Option<&mut Vec<Check>>,
) -> bool {
    let distance_squared = (0..3)
        .map(|i| (weapon.at[i] - hurt.at[i]).pow(2))
        .sum::<i64>();
    let threshold_squared = (weapon.radius + hurt.radius).pow(2);
    let result = if distance_squared > threshold_squared {
        Decision::Miss
    } else if already {
        Decision::AlreadyHit
    } else if dodged {
        Decision::Dodged
    } else {
        Decision::Hit
    };
    if let Some(log) = trace {
        log.push(Check {
            candidate,
            weapon,
            hurt,
            distance_squared,
            threshold_squared,
            result,
        })
    }
    result == Decision::Hit
}

impl Hunt {
    pub fn zones(&self, boss: Boss, tick: u32) -> Zones {
        let low = boss.cast.is_some_and(|c| {
            let p = self.pattern(c.index);
            tick >= c.start + u32::from(p.windup + p.active)
        });
        Zones {
            crown: Sphere {
                at: base(boss.at, boss.aim, 0, if low { 6120 } else { 9750 }, 8140),
                radius: 3970,
            },
            shell: Sphere {
                at: base(boss.at, boss.aim, 0, 6820, 0),
                radius: 8560,
            },
        }
    }
    pub fn blade(&self, m: &Member, tick: u32) -> Option<Sample> {
        let a = m.swing?;
        let w = self.weapon(a.heavy);
        let frame = tick.checked_sub(a.start + u32::from(w.windup))?;
        let &[window, side, y, reach] = w.path.get(frame as usize)?;
        Some(Sample {
            frame: frame as u16,
            window: window as u8,
            volume: Sphere {
                at: base(m.body.feet().world(), a.aim, side, y, reach),
                radius: w.radius,
            },
        })
    }

    /// For a circular wave the closest bearing is target-specific.
    pub fn hazard(&self, boss: Boss, tick: u32, toward: Point) -> Option<Sample> {
        let c = boss.cast?;
        let p = self.pattern(c.index);
        let frame = tick.checked_sub(c.start + u32::from(p.windup))?;
        if frame >= u32::from(p.active) {
            return None;
        }
        let n = i64::from(p.active) - 1;
        let i = i64::from(frame);
        let at = match p.kind {
            Pattern::Sweep => {
                let x = 2 * i - n;
                let z = n - x.abs();
                let [side, forward] = direction([x, z], [0, METRE]);
                base(
                    boss.at,
                    boss.aim,
                    side * p.reach / METRE,
                    4520,
                    forward * p.reach / METRE,
                )
            }
            Pattern::Crash => {
                let [x, _, z] = c.mark;
                [x, (5 * METRE - 8 * METRE * i / n).max(0), z]
            }
            Pattern::Ripple => {
                let radial = direction(difference(boss.at, toward), boss.aim);
                base(boss.at, radial, 0, 560, p.reach * i / n)
            }
        };
        Some(Sample {
            frame: frame as u16,
            window: 1,
            volume: Sphere {
                at,
                radius: p.radius,
            },
        })
    }

    pub(super) fn contacts(
        &self,
        s: &mut State,
        e: &mut Events,
        mut trace: Option<&mut Vec<Check>>,
    ) {
        let zones = self.zones(s.boss, s.tick);
        for (i, m) in s.members.iter_mut().enumerate() {
            if m.hp == 0 {
                continue;
            }
            let Some(pose) = self.blade(m, s.tick) else {
                continue;
            };
            let a = m.swing.as_mut().unwrap();
            let damage = self.weapon(a.heavy).damage;
            let bit = 1u8 << (pose.window - 1);
            for (zone, hurt, damage) in [
                (Zone::Crown, zones.crown, damage * 2),
                (Zone::Shell, zones.shell, damage),
            ] {
                let hit = Hit {
                    attacker: i as u8,
                    target: ADVERSARY,
                    start: a.start,
                    window: pose.window,
                    sample: pose.frame,
                    zone,
                    damage,
                };
                if probe(hit, pose.volume, hurt, false, a.hit & bit != 0, &mut trace) {
                    a.hit |= bit;
                    e.strikes.push(hit);
                    break;
                }
            }
        }
        if let Some(mut c) = s.boss.cast {
            let p = self.pattern(c.index);
            for (i, m) in s.members.iter().enumerate() {
                if m.hp == 0 {
                    continue;
                }
                let Some(pose) = self.hazard(s.boss, s.tick, m.body.feet().world()) else {
                    continue;
                };
                let hit = Hit {
                    attacker: ADVERSARY,
                    target: i as u8,
                    start: c.start,
                    window: pose.window,
                    sample: pose.frame,
                    zone: Zone::Body,
                    damage: p.damage,
                };
                let bit = 1u8 << i;
                if probe(
                    hit,
                    pose.volume,
                    closest(m.body, pose.volume.at),
                    s.tick < m.dodge_until,
                    c.hit & bit != 0,
                    &mut trace,
                ) {
                    c.hit |= bit;
                    e.strikes.push(hit);
                }
            }
            s.boss.cast = Some(c);
        }

        for hit in &e.strikes {
            if hit.target == ADVERSARY {
                s.boss.hp = s.boss.hp.saturating_sub(u32::from(hit.damage));
                s.members[hit.attacker as usize].contributed = true;
            } else {
                let m = &mut s.members[hit.target as usize];
                m.hp = m.hp.saturating_sub(hit.damage);
                if m.hp == 0 {
                    m.swing = None;
                    m.recover_at = s.tick + 240;
                    e.down.push(hit.target);
                }
            }
        }
        if s.boss.hp == 0 {
            e.defeat = true;
            s.rest_until = s.tick + REST;
            for (i, m) in s.members.iter_mut().enumerate() {
                if m.contributed {
                    m.rewards += 1;
                    e.rewards.push(Reward {
                        round: s.round,
                        slot: i as u8,
                        count: m.rewards,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equality_and_priority_are_exact() {
        let candidate = Hit {
            attacker: 0,
            target: 4,
            start: 18,
            window: 1,
            sample: 0,
            zone: Zone::Crown,
            damage: 6,
        };
        let a = Sphere {
            at: [0; 3],
            radius: 2,
        };
        let mut b = Sphere {
            at: [0, 3, 4],
            radius: 3,
        };
        let mut logs = vec![];
        assert!(probe(candidate, a, b, false, false, &mut Some(&mut logs)));
        assert!(!probe(candidate, a, b, true, false, &mut Some(&mut logs)));
        assert!(!probe(candidate, a, b, true, true, &mut Some(&mut logs)));
        b.at[0] = 1;
        assert!(!probe(candidate, a, b, false, false, &mut Some(&mut logs)));
        assert_eq!(
            logs.iter().map(|x| x.result).collect::<Vec<_>>(),
            [
                Decision::Hit,
                Decision::Dodged,
                Decision::AlreadyHit,
                Decision::Miss
            ]
        );
    }
}
