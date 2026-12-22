//! Search controller inputs in the current collision space. A cell path for
//! the fox cannot express a clipped final step or an interaction at arm's reach.
use super::*;
use space3::MAX_GROUNDED_TRAVEL as STEP;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const REQUEST_LIMIT: u32 = 65_536;
const ROUTE_LIMIT: u32 = 8_192;

pub(super) struct Goal {
    target: Target,
    clear: Option<Space>,
}

enum Target {
    Touch(Solid),
    Near(Point, i64),
}

impl Goal {
    pub(super) fn new(task: &Task, mission: &Mission) -> io::Result<Self> {
        let p = &mission.plan;
        let (target, created) = match task.job {
            Job::Move => {
                let [x, z] = task
                    .xz
                    .ok_or_else(|| invalid("A move needs an xz destination"))?;
                let radius = task.radius.unwrap_or(STEP);
                if !mission.contains([x, 0, z]) || !(0..=MAX_RADIUS).contains(&radius) {
                    return Err(invalid(
                        "Expected a destination on the floor and a radius up to eight metres",
                    ));
                }
                (Target::Near([x, 0, z], radius), None)
            }
            Job::Fell => (Target::Touch(p.tree), Some(p.log)),
            Job::Build => (Target::Touch(p.shelter), Some(p.shelter)),
            Job::Pickup | Job::Deposit => {
                let rule = p
                    .hauling
                    .ok_or_else(|| invalid("Pickup and deposit require hauling"))?;
                if task.job == Job::Pickup {
                    (Target::Touch(p.log), None)
                } else {
                    (Target::Near(rule.depot, REACH), None)
                }
            }
            Job::Tend | Job::Warm => {
                let rule = p
                    .survival
                    .ok_or_else(|| invalid("Tend and warm require a hearth"))?;
                let radius = if task.job == Job::Warm {
                    rule.radius
                } else {
                    REACH
                };
                (Target::Near(rule.hearth, radius), None)
            }
        };
        // Reaching an interaction from inside its new solid would reject the edit.
        let clear = created
            .map(|item| Space::new(vec![mission.floor, item]))
            .transpose()
            .map_err(|_| invalid("Invalid construction target"))?;
        Ok(Self { target, clear })
    }

    pub(super) fn reached(&self, feet: Point) -> bool {
        let close_enough = match self.target {
            Target::Touch(s) => close(feet, s),
            Target::Near(p, radius) => survival::within(feet, p, radius),
        };
        close_enough
            && self
                .clear
                .as_ref()
                .is_none_or(|space| space.spawn(feet).is_ok())
    }

    fn estimate(&self, feet: Point) -> u32 {
        let (min, max, r) = match self.target {
            Target::Touch(s) => (s.min, s.max, REACH),
            Target::Near(p, r) => (p, p, r),
        };
        // Even the square enclosing the reach disc needs this many single-axis inputs.
        [0, 2]
            .into_iter()
            .map(|i| {
                let d = (feet[i] - feet[i].clamp(min[i] - r, max[i] + r)).abs();
                ((d + STEP - 1) / STEP) as u32
            })
            .sum()
    }
}

struct Node {
    body: Body,
    cost: u32,
    parent: Option<(Point, Action)>,
}

pub(super) enum Route {
    Steps(Vec<Action>),
    Blocked,
    Limit,
}

pub(super) fn walk(game: &Game<'_>, from: Body, goal: &Goal, spent: &mut u32) -> io::Result<Route> {
    let start = from.feet().world();
    let mut nodes = BTreeMap::from([(
        start,
        Node {
            body: from,
            cost: 0,
            parent: None,
        },
    )]);
    let mut queue = BTreeSet::from([(goal.estimate(start), Reverse(0), start)]);
    let stop = (*spent + ROUTE_LIMIT).min(REQUEST_LIMIT);
    while let Some((_, Reverse(cost), at)) = queue.pop_first() {
        if goal.reached(at) {
            let mut path = Vec::with_capacity(cost as usize);
            let mut cursor = at;
            while let Some((prev, action)) = nodes[&cursor].parent {
                path.push(action);
                cursor = prev;
            }
            return Ok(Route::Steps(path));
        }
        if *spent >= stop {
            return Ok(Route::Limit);
        }
        *spent += 1;
        let body = nodes[&at].body;
        for action in [Action::West, Action::East, Action::North, Action::South] {
            let (dest, _) = game.project_move(body, action)?;
            let to = dest.feet().world();
            let next = cost + 1;
            if let Some(known) = nodes.get(&to) {
                if known.cost <= next {
                    continue;
                }
                queue.remove(&(known.cost + goal.estimate(to), Reverse(known.cost), to));
            }
            nodes.insert(
                to,
                Node {
                    body: dest,
                    cost: next,
                    parent: Some((at, action)),
                },
            );
            queue.insert((next + goal.estimate(to), Reverse(next), to));
        }
    }
    Ok(Route::Blocked)
}
