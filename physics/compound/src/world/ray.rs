use super::{Bounds, Channel, Key, Point, Response, Result, World};
use crate::{
    Cell, Position, REGION,
    geometry::{bounded, sub},
};
use serde::{Deserialize, Serialize};
use std::{array::from_fn, collections::BTreeSet};

/// 4096 metres per component. One time bin moves at most one grid unit per axis.
pub const RAY_STEPS: u32 = 1 << 24;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ray {
    pub channel: Channel,
    pub from: Point,
    pub to: Point,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RayHit {
    pub key: Key,
    pub part: String,
    pub bone: String,
    pub material: String,
    pub response: Response,
    pub tick: u32,
    pub point: Point,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Trace {
    pub cells: usize,
    pub candidates: usize,
    pub exact_tests: usize,
    pub hits: Vec<RayHit>,
    pub first_block: Option<usize>,
}

impl Ray {
    fn cells(self) -> Result<BTreeSet<Cell>> {
        let mut at = Position::split(self.from)?.region;
        let end = Position::split(self.to)?.region;
        let delta = sub(self.to, self.from);
        if !bounded(delta, i64::from(RAY_STEPS)) {
            return Err("ray exceeds 4096 m on an axis".into());
        }
        let dir = delta.map(|d| d.signum() as i32);
        let length = delta.map(i64::abs);
        let mut out = BTreeSet::from([at]);
        while at != end {
            let mut first = None;
            let mut mask = 0;
            for i in 0..3 {
                if at[i] == end[i] {
                    continue;
                }
                let edge = (i64::from(at[i]) + i64::from(dir[i] > 0)) * REGION;
                let t = (edge - self.from[i]).abs();
                match first {
                    Some((n, d)) if t * d > n * length[i] => continue,
                    Some((n, d)) if t * d == n * length[i] => mask |= 1 << i,
                    _ => {
                        mask = 1 << i;
                        first = Some((t, length[i]));
                    }
                }
            }
            // A mixed-sign corner can touch a shape in an adjacent cell for
            // just one instant. Visit every non-empty subset of tied axes.
            for subset in 1..=mask {
                if subset & mask != subset {
                    continue;
                }
                out.insert(from_fn(|i| {
                    if subset & (1 << i) != 0 {
                        at[i] + dir[i]
                    } else {
                        at[i]
                    }
                }));
            }
            for i in 0..3 {
                if mask & (1 << i) != 0 {
                    at[i] += dir[i];
                }
            }
        }
        Ok(out)
    }
}

impl World {
    /// Finite zero-width segment. Keep hits behind the first blocker for inspection.
    pub fn trace(&self, ray: Ray) -> Result<Trace> {
        let cells = ray.cells()?;
        let candidates: BTreeSet<_> = cells
            .iter()
            .filter_map(|c| self.grid.get(c))
            .flatten()
            .collect();
        let bounds = Bounds {
            min: from_fn(|i| ray.from[i].min(ray.to[i])),
            max: from_fn(|i| ray.from[i].max(ray.to[i])),
        };
        let mut out = Trace {
            cells: cells.len(),
            candidates: candidates.len(),
            exact_tests: 0,
            hits: Vec::new(),
            first_block: None,
        };
        for key in candidates {
            let s = &self.shapes[key];
            let response = s.channels.get(ray.channel);
            if response == Response::Ignore || !s.bounds.touches(bounds) {
                continue;
            }
            out.exact_tests += 1;
            let Some(tick) = s.core.ray_tick(ray.from, ray.to, s.radius) else {
                continue;
            };
            let point = from_fn(|i| {
                ray.from[i] + (ray.to[i] - ray.from[i]) * i64::from(tick) / i64::from(RAY_STEPS)
            });
            out.hits.push(RayHit {
                key: key.as_ref().clone(),
                material: s.surface().id.clone(),
                bone: s.body().bone.clone(),
                part: s.part().to_owned(),
                response,
                tick,
                point,
            });
        }
        out.hits
            .sort_by(|a, b| a.tick.cmp(&b.tick).then_with(|| a.key.cmp(&b.key)));
        out.first_block = out.hits.iter().position(|h| h.response == Response::Block);
        Ok(out)
    }
}
