use super::*;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
};

pub const NAV_BUDGET: u32 = 32768;

#[derive(Clone)]
pub(super) struct Route {
    pub jobs: Vec<Job>,
}
#[derive(Clone)]
pub(super) struct Job {
    pub site: usize,
    pub points: Vec<Coord>,
}
fn distance(a: Cell, b: Cell) -> u32 {
    a[0].abs_diff(b[0]) + a[1].abs_diff(b[1])
}
fn shifted(land: &Land, p: Cell, off: Coord) -> Coord {
    let p = units(p);
    land.clamp([p[0] + off[0], p[1] + off[1]])
}
fn clear(land: &Land, a: Coord, b: Coord) -> bool {
    // Leave room for rounding at a turn between axis-aligned legs.
    land.props.iter().all(|p| {
        let at = units(p.at);
        let near = std::array::from_fn(|i| at[i].clamp(a[i].min(b[i]), a[i].max(b[i])));
        let bound = i64::from(p.clearance() + M / 6);
        dist2(at, near) >= bound * bound
    })
}

fn path(land: &Land, start: Cell, end: Cell, off: Coord, budget: &mut u32) -> Result<Vec<Coord>> {
    let mut seen = BTreeMap::from([(start, (0u32, start))]);
    let mut open = BinaryHeap::from([Reverse((distance(start, end), distance(start, end), start))]);
    while let Some(Reverse((total, h, p))) = open.pop() {
        let g = seen[&p].0;
        if total != g + h {
            continue;
        }
        if p == end {
            let mut corners = vec![shifted(land, end, off)];
            let mut cur = end;
            let mut dir = None;
            while cur != start {
                let prev = seen[&cur].1;
                let d = [cur[0] - prev[0], cur[1] - prev[1]];
                if dir.is_some_and(|old| old != d) {
                    corners.push(shifted(land, cur, off));
                }
                dir = Some(d);
                cur = prev;
            }
            corners.reverse();
            return Ok(corners);
        }
        *budget = budget.checked_sub(1).ok_or("navigation_budget")?;
        for [x, z] in [[1, 0], [0, 1], [-1, 0], [0, -1]] {
            let v = [p[0] + x, p[1] + z];
            let d = g + 1;
            if !land.contains(v)
                || seen.get(&v).is_some_and(|a| a.0 <= d)
                || !clear(land, shifted(land, p, off), shifted(land, v, off))
            {
                continue;
            }
            seen.insert(v, (d, p));
            let next = distance(v, end);
            open.push(Reverse((d + next, next, v)));
        }
    }
    Err("unreachable_site")
}

impl Route {
    pub fn plan(m: &Mission, slot: usize, budget: &mut u32) -> Result<Self> {
        let mut jobs = vec![];
        let mut from = m.spawn[slot];
        let mut off = [[-3, -7], [7, -3], [-7, 3], [3, 7]][slot].map(|v| v * (M / 8));
        if !clear(&m.land, units(from), shifted(&m.land, from, off)) {
            off = [0, 0];
        }
        for name in &m.routes[slot] {
            let site = m.land.index(name).ok_or("unknown_site")?;
            let to = m.land.sites[site].at;
            let mut points = path(&m.land, from, to, off, budget)?;
            if off != [0, 0] && jobs.is_empty() {
                points.insert(0, shifted(&m.land, from, off));
            }
            jobs.push(Job { site, points });
            from = to;
        }
        Ok(Self { jobs })
    }
}

fn axis(a: i32, b: i32) -> i8 {
    if a.abs_diff(b) <= 256 {
        0
    } else if a < b {
        1
    } else {
        -1
    }
}
impl Job {
    pub fn direction(&self, at: Coord, index: usize) -> [i8; 2] {
        let next = self.points[index];
        [axis(at[0], next[0]), axis(at[1], next[1])]
    }
}
