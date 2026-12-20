use super::{Fault, Outcome, Scenario};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use taktvale_action::{Event, Frame, Hit, Id};

pub const MAX_ATTEMPTS: u32 = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case", deny_unknown_fields)]
pub enum Failure {
    DuplicateHit {
        tick: u32,
        hit: Hit,
    },
    DamageMismatch {
        tick: u32,
        actor: Id,
        hits: Vec<Hit>,
        expected: u8,
        observed: u8,
    },
    HpMismatch {
        actor: Id,
        expected: u8,
        observed: u8,
    },
}

impl Failure {
    pub fn field(&self) -> &'static str {
        match self {
            Self::DuplicateHit { .. } => "events.hit",
            Self::DamageMismatch { .. } => "fighter.hp",
            Self::HpMismatch { .. } => "goals.hp",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub limit: u32,
    pub attempts: u32,
    pub exhausted: bool,
}

pub(super) fn combat_failure(frames: &[Frame]) -> Option<Failure> {
    let mut seen = BTreeSet::new();
    for (index, frame) in frames.iter().enumerate() {
        let tick = index as u32;
        let mut hits = Vec::new();
        for event in &frame.events {
            if let Event::Hit(hit) = event {
                if !seen.insert(*hit) {
                    return Some(Failure::DuplicateHit { tick, hit: *hit });
                }
                hits.push(*hit);
            }
        }
        // Rules 1 specifies three HP per distinct contact, including simultaneous hits.
        for slot in 0..taktvale_action::SLOTS {
            let actor = Id(slot as u8, 1);
            let Some(mut expected) = frame.before.hp(actor) else {
                continue;
            };
            for hit in &hits {
                if hit.target == actor {
                    expected = expected.saturating_sub(3);
                }
            }
            let observed = frame.after.hp(actor).unwrap_or(0);
            if expected != observed {
                hits.retain(|h| h.target == actor);
                return Some(Failure::DamageMismatch {
                    tick,
                    actor,
                    hits,
                    expected,
                    observed,
                });
            }
        }
    }
    None
}

pub fn check(case: &Scenario) -> Result<(Option<Failure>, Vec<Outcome>), Fault> {
    let (goals, frames) = case.simulate()?;
    let failure = combat_failure(&frames).or_else(|| {
        goals
            .iter()
            .find(|g| g.code.is_some())
            .map(|g| Failure::HpMismatch {
                actor: g.actor,
                expected: g.expected,
                observed: g.observed,
            })
    });
    Ok((failure, goals))
}

fn candidates(case: &Scenario) -> impl Iterator<Item = Scenario> + '_ {
    let ticks = (1..case.ticks).map(|end| {
        let mut next = case.clone();
        next.ticks = end;
        next.commands.retain(|cmd| cmd.tick < end);
        next
    });
    let actors = case
        .fighters
        .iter()
        .filter(|f| !case.goals.iter().any(|g| g.actor.0 == f.slot))
        .map(|f| {
            let mut next = case.clone();
            next.fighters.retain(|other| other.slot != f.slot);
            next.commands.retain(|cmd| cmd.actor.0 != f.slot);
            next
        });
    let n = case.commands.len();
    let widths = std::iter::successors((n > 0).then_some(n), |&width| {
        (width > 1).then(|| width.div_ceil(2))
    });
    let commands = widths.flat_map(move |width| {
        (0..n).step_by(width).map(move |start| {
            let mut next = case.clone();
            next.commands.drain(start..(start + width).min(n));
            next
        })
    });
    ticks.chain(actors).chain(commands)
}

pub fn reduce(original: &Scenario, limit: u32) -> Result<(Scenario, Failure, Search), Fault> {
    if !(1..=MAX_ATTEMPTS).contains(&limit) {
        return Err(Fault::new("invalid_limit"));
    }
    let (failure, goals) = check(original)?;
    let signature = failure.ok_or_else(|| Fault::new("no_failure"))?;
    let mut best = original.clone();
    best.fighters.sort_by_key(|f| f.slot);
    best.commands.sort_by_key(|c| (c.tick, c.actor));
    let mut search = Search {
        limit,
        attempts: 0,
        exhausted: false,
    };
    loop {
        let mut better = None;
        for candidate in candidates(&best) {
            if search.attempts == limit {
                search.exhausted = true;
                break;
            }
            search.attempts += 1;
            let Ok((Some(failure), outcomes)) = check(&candidate) else {
                continue;
            };
            // A shorter run can preserve the symptom while breaking an unrelated goal.
            if failure == signature && outcomes == goals {
                better = Some(candidate);
                break;
            }
        }
        let Some(next) = better else { break };
        best = next;
    }
    Ok((best, signature, search))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_contact_in_one_window_is_distinct_from_a_later_window() {
        let case = Scenario::parse(crate::SAMPLE.as_bytes()).unwrap();
        let (_, mut frames) = case.simulate().unwrap();
        assert_eq!(combat_failure(&frames), None);
        let Event::Hit(hit) = frames[1].events[0] else {
            panic!("expected hit")
        };
        frames[2].events.push(Event::Hit(hit));
        assert_eq!(
            combat_failure(&frames),
            Some(Failure::DuplicateHit { tick: 2, hit })
        );
    }

    #[test]
    fn missing_damage_evidence_identifies_the_affected_actor() {
        let case = Scenario::parse(crate::SAMPLE.as_bytes()).unwrap();
        let (_, mut frames) = case.simulate().unwrap();
        frames[1].events.remove(0);
        assert_eq!(
            combat_failure(&frames),
            Some(Failure::DamageMismatch {
                tick: 1,
                actor: Id(1, 1),
                hits: vec![],
                expected: 6,
                observed: 3
            })
        );
    }
}
