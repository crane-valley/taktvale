//! Test relative motion between two sampled poses without touching a live world.
use super::{Bounds, Key, Pose, Probe, Response, Rig, World};
use crate::{
    Geometry, Point, Result,
    geometry::{Core, add, sub},
};
use serde::Serialize;
use std::{array::from_fn, collections::BTreeMap};

enum Change {
    Translate(Point),
    Endpoints {
        start: [Point; 2],
        travel: [Point; 2],
    },
    RotatedSolid,
}

pub struct Transition {
    start: World,
    paths: Vec<(Key, Bounds, Change)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// Exact intersection at some time in a straight relative sweep.
    Sweep,
    /// Confirmed overlap at an endpoint or an interior sample of the trajectory.
    Sample,
    /// The interval could not be separated within the work or precision limit.
    Uncertain,
}

#[derive(Debug, Serialize)]
pub struct Crossing {
    pub key: Key,
    pub part: String,
    pub response: Response,
    pub evidence: Evidence,
}

impl Rig {
    /// A sphere centre or each oriented capsule endpoint moves linearly between
    /// keys. Split at changes to membership, teleports and curved trajectories.
    pub fn transition(&self, from: &Pose, to: &Pose) -> Result<Transition> {
        let mut start = World::default();
        let mut end = World::default();
        start.place(&self.data.model, self, from)?;
        end.place(&self.data.model, self, to)?;
        if !start.shapes.keys().eq(end.shapes.keys()) {
            return Err("split the track at shape activation changes".into());
        }
        let first: BTreeMap<_, _> = from.bones.iter().map(|b| (&b.id, b)).collect();
        let last: BTreeMap<_, _> = to.bones.iter().map(|b| (&b.id, b)).collect();
        let shapes: BTreeMap<_, _> = self
            .data
            .bodies
            .iter()
            .flat_map(|b| &b.shapes)
            .map(|s| (&s.id, s))
            .collect();
        let mut paths = Vec::new();
        for (key, prev) in &start.shapes {
            let next = &end.shapes[key];
            let range = prev.bounds.merge(next.bounds);
            range.cells()?;
            let shape = shapes[&key.shape];
            let a = first[&prev.bone];
            let b = last[&prev.bone];
            let change = match shape.geometry {
                Geometry::Sphere { .. } => {
                    Change::Translate(sub(next.core.points[0], prev.core.points[0]))
                }
                Geometry::Capsule { half_length, .. } => {
                    // The static core sorts its endpoints. Preserve the orientation
                    // here or a rotating capsule could swap its tip and root.
                    let start = shape.axis(a, half_length);
                    let finish = shape.axis(b, half_length);
                    let travel = from_fn(|i| sub(finish[i], start[i]));
                    if travel[0] == travel[1] {
                        Change::Translate(travel[0])
                    } else {
                        Change::Endpoints { start, travel }
                    }
                }
                _ if a.rotation.equivalent(b.rotation) => {
                    Change::Translate(sub(b.position, a.position))
                }
                _ => Change::RotatedSolid,
            };
            paths.push((key.clone(), range, change));
        }
        Ok(Transition { start, paths })
    }
}

impl Transition {
    pub fn probe(&self, probe: Probe) -> Result<Vec<Crossing>> {
        let (_, bounds, _) = probe.prepare()?;
        let fixed = Core::sweep(probe.a, probe.b, [0; 3]);
        let mut out = vec![];
        for (key, range, change) in &self.paths {
            let s = &self.start.shapes[key];
            let response = s.channels.get(probe.channel);
            if response == Response::Ignore {
                continue;
            }
            if matches!(change, Change::RotatedSolid) {
                return Err(format!(
                    "{}: rotating solids require a separate track",
                    key.shape
                ));
            }
            if !range.touches(bounds) {
                continue;
            }
            let radius = s.radius + probe.radius;
            let evidence = match change {
                Change::Translate(offset) => {
                    let relative = sub(probe.delta, *offset);
                    let shape = Core::sweep(probe.a, probe.b, relative);
                    // A long relative sweep can exceed the static kernel's bound
                    // even though each object individually moved less than 64 m.
                    let limit = shape.bounds(0);
                    if (0..3).any(|i| limit.max[i] - limit.min[i] > crate::REGION) {
                        return Err("subdivide the relative sweep".into());
                    }
                    s.core
                        .distance(&shape)
                        .intersects(radius, true)
                        .then_some(Evidence::Sweep)
                }
                Change::Endpoints { start, travel } => {
                    let motion = travel.map(|v| sub(v, probe.delta));
                    let speed = motion
                        .map(|d| d.map(i64::abs).into_iter().sum::<i64>())
                        .into_iter()
                        .max()
                        .unwrap();
                    let mut track = Interval {
                        start: *start,
                        motion,
                        radius,
                        speed,
                        fixed: &fixed,
                        remaining: 127,
                    };
                    if track.confirmed(0) || track.confirmed(STEPS) {
                        Some(Evidence::Sample)
                    } else {
                        track.search(0, STEPS)
                    }
                }
                Change::RotatedSolid => unreachable!(),
            };
            if let Some(evidence) = evidence {
                out.push(Crossing {
                    key: key.clone(),
                    part: s.part.clone(),
                    response,
                    evidence,
                });
            }
        }
        Ok(out)
    }
}

const STEPS: i64 = 1 << 14;
struct Interval<'a> {
    start: [Point; 2],
    motion: [Point; 2],
    radius: i64,
    speed: i64,
    fixed: &'a Core,
    remaining: u8,
}

impl Interval<'_> {
    fn sample(&self, t: i64) -> (crate::geometry::Distance, i64) {
        let mut error = 0;
        let [a, b] = from_fn(|i| {
            add(
                self.start[i],
                self.motion[i].map(|v| {
                    let numerator = t * v;
                    if numerator % STEPS != 0 {
                        error = 1;
                    }
                    (numerator + numerator.signum() * STEPS / 2) / STEPS
                }),
            )
        });
        let core = Core::sweep(a, b, [0; 3]);
        (core.distance(self.fixed), error)
    }
    fn confirmed(&self, t: i64) -> bool {
        let (d, error) = self.sample(t);
        d.intersects(self.radius - error, true)
    }
    fn search(&mut self, lo: i64, hi: i64) -> Option<Evidence> {
        if self.remaining == 0 {
            return Some(Evidence::Uncertain);
        }
        self.remaining -= 1;
        let mid = (lo + hi) / 2;
        let (d, error) = self.sample(mid);
        // Rounding each endpoint moves it less than one unit. A convex
        // combination cannot move faster than the fastest endpoint.
        if d.intersects(self.radius - error, true) {
            return Some(Evidence::Sample);
        }
        let drift = (self.speed * (hi - mid) + STEPS - 1) / STEPS;
        if !d.intersects(self.radius + error + drift, true) {
            return None;
        }
        if hi - lo <= 1 {
            return Some(Evidence::Uncertain);
        }
        let left = self.search(lo, mid);
        if left == Some(Evidence::Sample) {
            return left;
        }
        self.search(mid, hi).or(left)
    }
}
