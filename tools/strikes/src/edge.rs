//! Find the nearest legal height outside the first accepted zone, then replay both sides.
use crate::path::Attack;
use anyhow::{Context, Error, Result, ensure};
use serde::Serialize;
use taktvale_action::{
    frontier::{Journal, Save},
    hunt::{ADVERSARY, Check, Decision, Hit, State},
};

#[derive(Serialize)]
pub struct Edge {
    pub input: u32,
    pub boundary: u32,
    pub sample: usize,
    pub original: Check,
    pub inside: Check,
    pub outside: Check,
    pub inside_strike: Option<Hit>,
    pub outside_strike: Option<Hit>,
    pub inside_by: i64,
    pub outside_by: i64,
}

fn selected(state: &State, attack: Attack, check: &Check) -> bool {
    let hit = check.candidate;
    hit.target == ADVERSARY
        && check.result == Decision::Hit
        && state.members[usize::from(hit.attacker)]
            .swing
            .is_some_and(|s| s.start == hit.start && s.heavy == (attack == Attack::Heavy))
}

struct Probe {
    input: u32,
    check: Check,
    prior: Vec<(u32, Vec<Hit>)>,
}

fn first(source: &Save, attack: Attack) -> Result<Probe> {
    let mut prior = Vec::new();
    let mut log = Journal::new(source.mission.clone()).map_err(Error::msg)?;
    for input in 0..source.tick {
        let state = *log.game().hunt().state();
        let (events, checks) = log
            .inspect(source.at(input).map_err(Error::msg)?)
            .map_err(Error::msg)?;
        if let Some(check) = checks.into_iter().find(|c| selected(&state, attack, c)) {
            return Ok(Probe {
                input,
                check,
                prior,
            });
        }
        if let Some(combat) = events.combat
            && !combat.strikes.is_empty()
        {
            prior.push((input, combat.strikes));
        }
    }
    anyhow::bail!("No accepted hit by the selected attack in this save")
}

// A hit includes equality. Use the remaining squared vertical separation
// after fixing both horizontal coordinates, including their integer rounding.
fn offsets(check: &Check, height: i64) -> Result<(i64, i64)> {
    let dy = check.weapon.at[1] - check.hurt.at[1];
    let span = (check.threshold_squared - check.distance_squared + dy * dy).isqrt();
    let outside = [-span - dy - 1, span - dy + 1]
        .into_iter()
        .filter(|delta| (0..=24576).contains(&(height + delta)))
        .min_by_key(|delta| (delta.abs(), *delta))
        .context("The first hit covers the entire legal height range")?;
    Ok((outside - outside.signum(), outside))
}

fn test(
    source: &Save,
    attack: Attack,
    probe: &Probe,
    delta: i64,
    decision: Decision,
) -> Result<(Check, Option<Hit>)> {
    let original = probe.check;
    let input = probe.input;
    let mut earlier = probe.prior.iter();
    let mut variant = source.mission.clone();
    let index = usize::from(original.candidate.sample);
    attack.weapon(&mut variant.weapons).path[index][2] += delta;
    let mut log = Journal::new(variant).map_err(Error::msg)?;
    for t in 0..input {
        let event = log
            .step(source.at(t).map_err(Error::msg)?)
            .map_err(Error::msg)?;
        // Earlier accepted strikes by a different weapon are part of the
        // baseline. Verify them as well, even if the target later agrees.
        if let Some(combat) = event.combat
            && !combat.strikes.is_empty()
        {
            ensure!(
                earlier.next() == Some(&(t, combat.strikes)),
                "The shared path changes an earlier hit"
            );
        }
    }
    ensure!(earlier.next().is_none(), "An earlier hit disappeared");
    let state = *log.game().hunt().state();
    let (events, checks) = log
        .inspect(source.at(input).map_err(Error::msg)?)
        .map_err(Error::msg)?;
    let next = checks
        .into_iter()
        .find(|c| c.candidate == original.candidate)
        .context("Another hit preempted the selected zone")?;
    let swing = state.members[usize::from(original.candidate.attacker)]
        .swing
        .context("Missing swing")?;
    ensure!(
        swing.heavy == (attack == Attack::Heavy),
        "Different attack at the selected input"
    );
    let mut expected = original.weapon;
    expected.at[1] += delta;
    ensure!(
        next.weapon == expected && next.hurt == original.hurt && next.result == decision,
        "Replaying the edit changed the target or another contact"
    );
    // Missing the crown may still hit the shell on the same input.
    let strike = events.combat.and_then(|e| {
        e.strikes
            .into_iter()
            .find(|h| h.attacker == original.candidate.attacker)
    });
    Ok((next, strike))
}

pub fn find(source: &Save, attack: Attack) -> Result<Edge> {
    let probe = first(source, attack)?;
    let original = probe.check;
    let input = probe.input;
    let sample = usize::from(original.candidate.sample);
    let mut mission = source.mission.clone();
    let height = attack.weapon(&mut mission.weapons).path[sample][2];
    let (inside_by, outside_by) = offsets(&original, height)?;
    let (inside, inside_strike) = test(source, attack, &probe, inside_by, Decision::Hit)?;
    let (outside, outside_strike) = test(source, attack, &probe, outside_by, Decision::Miss)?;
    Ok(Edge {
        input,
        boundary: input + 1,
        sample,
        original,
        inside,
        outside,
        inside_strike,
        outside_strike,
        inside_by,
        outside_by,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::hunt::{Sphere, Zone};

    fn edge(dy: i64, height: i64) -> Result<(i64, i64)> {
        let c = Check {
            candidate: Hit {
                attacker: 0,
                target: ADVERSARY,
                start: 0,
                window: 1,
                sample: 0,
                zone: Zone::Crown,
                damage: 10,
            },
            weapon: Sphere {
                at: [3, dy, 0],
                radius: 2,
            },
            hurt: Sphere {
                at: [0, 0, 0],
                radius: 3,
            },
            distance_squared: 9 + dy * dy,
            threshold_squared: 25,
            result: Decision::Hit,
        };
        offsets(&c, height)
    }

    #[test]
    fn equality_is_inclusive_and_height_limits_choose_the_other_side() -> Result<()> {
        assert_eq!(edge(4, 100)?, (0, 1));
        assert_eq!(edge(-3, 100)?, (-1, -2));
        assert_eq!(edge(0, 100)?, (-4, -5));
        assert_eq!(edge(-3, 1)?, (7, 8));
        assert_eq!(edge(4, 24576)?, (-8, -9));
        Ok(())
    }
}
