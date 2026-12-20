//! Bounded joint input search. Only the combat engine advances a simulated tick.

use super::{
    Fault, Goal, Input, Scenario,
    reduce::{Failure, combat_failure},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use taktvale_action::{Action, Arena, Command, Frame, Id, Side};

pub const DEFAULT_STEPS: u32 = 16_384;
pub const MAX_STEPS: u32 = 65_536;
pub const POLICY: &str = "joint-dfs-v1";

pub fn sample() -> Result<Scenario, Fault> {
    let mut case = Scenario::parse(crate::SAMPLE.as_bytes())?;
    case.commands.clear();
    Ok(case)
}

const OPTIONS: [Option<Action>; 7] = [
    None,
    Some(Action::Attack),
    Some(Action::Dodge),
    Some(Action::Left),
    Some(Action::Right),
    Some(Action::Up),
    Some(Action::Down),
];

fn choices(arena: &Arena, player: Id, targets: &[Goal]) -> [Option<Action>; 7] {
    let (x, y) = arena.position(player).expect("ready player");
    let nearest = targets
        .iter()
        .filter(|g| arena.hp(g.actor).is_some_and(|hp| hp > g.hp))
        .filter_map(|g| {
            arena
                .position(g.actor)
                .map(|(tx, ty)| (x.abs_diff(tx).max(y.abs_diff(ty)), g.actor, tx, ty))
        })
        .min();
    let first = match nearest {
        None => None,
        Some((0..=1, ..)) => Some(Action::Attack),
        Some((_, _, tx, _)) if tx < x => Some(Action::Left),
        Some((_, _, tx, _)) if tx > x => Some(Action::Right),
        Some((_, _, _, ty)) if ty < y => Some(Action::Up),
        Some(_) => Some(Action::Down),
    };
    let mut options = OPTIONS;
    let index = options.iter().position(|a| *a == first).unwrap();
    options.swap(0, index);
    options
}

struct Branch {
    arena: Arena,
    players: Vec<(Id, [Option<Action>; 7])>,
    next: usize,
}

impl Branch {
    fn new(arena: Arena, targets: &[Goal]) -> Self {
        let players = arena
            .ready_players()
            .map(|id| (id, choices(&arena, id, targets)))
            .collect();
        Self {
            arena,
            players,
            next: 0,
        }
    }

    // Enumerate the Cartesian product lazily. The lowest actor ID changes fastest.
    fn inputs(&mut self) -> Option<Vec<Command>> {
        let mut index = self.next;
        let mut inputs = Vec::new();
        for (actor, options) in &self.players {
            if let Some(action) = options[index % OPTIONS.len()] {
                inputs.push(Command {
                    actor: *actor,
                    action,
                });
            }
            index /= OPTIONS.len();
        }
        if index != 0 {
            return None;
        }
        self.next += 1;
        Some(inputs)
    }
}

struct Search {
    case: Scenario,
    goals: Vec<Goal>,
    prefix: u32,
    limit: u32,
    steps: u32,
}

impl Search {
    fn metrics(&self) -> Value {
        json!({"policy":POLICY,"limit":self.limit,"steps":self.steps,"prefix_ticks":self.prefix})
    }

    fn unfinished(&self, exit: u8, code: &str) -> (u8, Value) {
        let status = if exit == 5 {
            "budget_exhausted"
        } else {
            "untested"
        };
        let goals: Vec<_> = self
            .goals
            .iter()
            .map(|g| {
                json!({
                    "actor":g.actor,"expected":g.hp,"status":status
                })
            })
            .collect();
        (
            exit,
            json!({"code":code,"goals":goals,"search":self.metrics()}),
        )
    }

    fn report(&self, frames: &[Frame], failure: Option<Failure>) -> (u8, Value) {
        let mut scenario = self.case.clone();
        scenario.commands.clear();
        for (tick, frame) in frames.iter().enumerate() {
            for cmd in &frame.commands {
                if scenario
                    .fighters
                    .iter()
                    .any(|f| f.slot == cmd.actor.0 && f.side == Side::Player)
                {
                    scenario.commands.push(Input {
                        tick: tick as u32,
                        actor: cmd.actor,
                        action: cmd.action,
                    });
                }
            }
        }
        // Replay through the ordinary runner, including idle ticks after an early violation.
        let Ok((goals, replayed)) = scenario.simulate() else {
            return self.unfinished(3, "replay_divergence");
        };
        if !replayed.starts_with(frames) {
            return self.unfinished(3, "replay_divergence");
        }
        let (code, mut trace) = scenario.trace(goals, replayed);
        trace["api"] = json!(1);
        trace["status"] = json!(if code == 0 { "ok" } else { "failed" });
        let id = crate::artifact::digest(&serde_json::to_vec(&json!(scenario)).unwrap());
        let mut result = json!({
            "search":self.metrics(),"scenario":scenario,"scenario_id":id,
            "goals":trace["goals"],"trace":trace
        });
        if let Some(failure) = failure {
            result["violation"] = json!(failure);
            return (3, result);
        }
        if code == 3 {
            result["code"] = json!("goals_unreachable");
        }
        (code, result)
    }

    fn explore(mut self, arena: Arena, mut path: Vec<Frame>) -> (u8, Value) {
        let failure = combat_failure(&path);
        if failure.is_some() || self.prefix == self.case.ticks {
            return self.report(&path, failure);
        }
        let targets: Vec<_> = self
            .goals
            .iter()
            .filter(|g| {
                self.case
                    .fighters
                    .iter()
                    .any(|f| f.slot == g.actor.0 && f.side == Side::Enemy)
            })
            .cloned()
            .collect();
        let mut stack = vec![Branch::new(arena, &targets)];
        let mut visited = BTreeSet::new();
        let mut witness = None;
        while let Some(branch) = stack.last_mut() {
            let Some(inputs) = branch.inputs() else {
                stack.pop();
                if !stack.is_empty() {
                    path.pop();
                }
                continue;
            };
            if self.steps == self.limit {
                return self.unfinished(5, "budget_exhausted");
            }
            self.steps += 1;
            let mut next = branch.arena;
            let Ok(frame) = next.step(&inputs) else {
                return self.unfinished(3, "search_transition");
            };
            path.push(frame);
            if let Some(failure) = combat_failure(&path) {
                return self.report(&path, Some(failure));
            }
            if path.len() == self.case.ticks as usize {
                if self
                    .goals
                    .iter()
                    .all(|g| next.hp(g.actor).unwrap_or(0) == g.hp)
                {
                    return self.report(&path, None);
                }
                witness.get_or_insert_with(|| path.clone());
            } else if visited.insert(next) {
                // Tick, generations, locks and contact memory are all part of Arena equality.
                stack.push(Branch::new(next, &targets));
                continue;
            }
            path.pop();
        }
        self.report(&witness.expect("each tick admits at least idle"), None)
    }
}

pub fn search(mut case: Scenario, limit: u32) -> Result<(u8, Value), Fault> {
    let (initial, goals) = case.initial()?;
    case.fighters.sort_by_key(|f| f.slot);
    case.goals = goals.clone();
    let prefix = case
        .commands
        .iter()
        .map(|cmd| cmd.tick + 1)
        .max()
        .unwrap_or(0);
    let mut path = Vec::new();
    if prefix > 0 {
        let mut fixed = case.clone();
        fixed.ticks = prefix;
        path = fixed.simulate()?.1;
    }
    let arena = path.last().map_or(initial, |frame| frame.after);
    Ok(Search {
        case,
        goals,
        prefix,
        limit,
        steps: 0,
    }
    .explore(arena, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_violation_overrides_passing_goals_and_divergence_blocks_publication() {
        let case = Scenario::parse(crate::SAMPLE.as_bytes()).unwrap();
        let (_, mut frames) = case.simulate().unwrap();
        let search = Search {
            goals: case.goals.clone(),
            case,
            prefix: 3,
            steps: 3,
            limit: 3,
        };
        let hit = frames[1]
            .events
            .iter()
            .find_map(|event| match event {
                taktvale_action::Event::Hit(hit) => Some(*hit),
                _ => None,
            })
            .unwrap();
        let (exit, report) = search.report(&frames, Some(Failure::DuplicateHit { tick: 2, hit }));
        assert_eq!(exit, 3);
        assert_eq!(report["violation"]["code"], "duplicate_hit");
        assert_eq!(report["trace"]["status"], "ok");

        frames[1].events.clear();
        let (exit, report) = search.report(&frames, None);
        assert_eq!(exit, 3);
        assert_eq!(report["code"], "replay_divergence");
        assert_eq!(report["goals"][0]["status"], "untested");
        assert!(report.get("trace").is_none());
    }
}
