//! Locate an observed contact and propose the smallest shared height correction.
mod heights;

use crate::path::Attack;
use anyhow::{Context, Error, Result, ensure};
use heights::{Heights, touching};
use serde::Serialize;
use taktvale_action::{
    frontier::{Journal, Save},
    hunt::{ADVERSARY, Check, Decision, Hit, PLAYERS, Weapon, Zone},
};

#[derive(Serialize)]
pub struct Proposal {
    pub input: u32,
    pub boundary: u32,
    pub attack: Attack,
    pub sample: usize,
    pub before: Check,
    pub height: i64,
    pub touching_by: [i64; 2],
    pub protected_checks: usize,
    pub legal_choices: usize,
    pub by: i64,
}

fn domains(w: &Weapon) -> Vec<Heights> {
    w.path.iter().map(|r| Heights::new(r[2])).collect()
}

pub fn propose(source: &Save, slot: u8, input: u32, zone: Zone) -> Result<Proposal> {
    ensure!(usize::from(slot) < PLAYERS, "Choose a slot from 0 to 3");
    ensure!(
        input < source.tick,
        "Choose a recorded input below {}",
        source.tick
    );
    let weapons = &source.mission.weapons;
    let mut light = domains(&weapons.light);
    let mut heavy = domains(&weapons.heavy);
    let mut log = Journal::new(source.mission.clone()).map_err(Error::msg)?;
    let mut selected = None;
    for t in 0..=input {
        let state = *log.game().hunt().state();
        let (_, checks) = log
            .inspect(source.at(t).map_err(Error::msg)?)
            .map_err(Error::msg)?;
        for c in checks {
            let hit = c.candidate;
            if hit.target != ADVERSARY {
                continue;
            }
            let swing = state.members[usize::from(hit.attacker)]
                .swing
                .context("Missing swing")?;
            ensure!(swing.start == hit.start, "Swing origin changed");
            let sample = usize::from(hit.sample);
            let (attack, path) = if swing.heavy {
                (Attack::Heavy, &mut heavy)
            } else {
                (Attack::Light, &mut light)
            };
            if t == input && hit.attacker == slot {
                ensure!(
                    swing.hit & (1_u8 << (hit.window - 1)) == 0,
                    "This swing already hit in window {}. Select an earlier input or edit the active windows",
                    hit.window
                );
                if hit.zone == zone {
                    selected = Some((attack, c));
                    continue;
                }
                // A crown contact ends this attacker's checks. A shell below a
                // newly accepted crown can disappear. Other slots stay protected.
                if zone == Zone::Crown {
                    continue;
                }
                ensure!(
                    c.result != Decision::Hit,
                    "The crown took priority. Select a recorded shell check"
                );
            }
            path[sample].keep(&c);
        }
    }
    let (attack, before) =
        selected.context("No active blade check for this slot, input and zone")?;
    let sample = usize::from(before.candidate.sample);
    let (weapon, path) = match attack {
        Attack::Light => (&weapons.light, light),
        Attack::Heavy => (&weapons.heavy, heavy),
    };
    let height = weapon.path[sample][2];
    let target = touching(&before).context(
        "Horizontal separation exceeds the combined radii. Change reach, lateral offset or timing",
    )?;
    ensure!(
        target.lo <= 24576 - height && target.hi >= -height,
        "No contact within the legal height range"
    );
    let mut bounds = path.into_iter().nth(sample).context("Missing sample")?;
    let (by, legal_choices) = bounds.nearest(target).context(
        "Every contacting height would change a protected decision. Try a different sample",
    )?;
    Ok(Proposal {
        input,
        boundary: input + 1,
        attack,
        sample,
        before,
        height,
        touching_by: [target.lo, target.hi],
        protected_checks: bounds.checks,
        legal_choices,
        by,
    })
}

fn decisions(checks: &[Check]) -> impl Iterator<Item = (Hit, Decision)> + '_ {
    checks.iter().map(|c| (c.candidate, c.result))
}

// Compare the actual baked recording. A height change moves sphere centers
// even on earlier misses, so compare their ordered decisions and game events.
pub fn confirm(proposal: &Proposal, source: &Save, variant: &Save) -> Result<Check> {
    let mut expected = source.mission.clone();
    proposal.attack.weapon(&mut expected.weapons).path[proposal.sample][2] += proposal.by;
    ensure!(
        expected == variant.mission && variant.tick > proposal.input,
        "Bake changed the mission or ended before the target"
    );
    let mut a = Journal::new(source.mission.clone()).map_err(Error::msg)?;
    let mut b = Journal::new(variant.mission.clone()).map_err(Error::msg)?;
    let target = proposal.before.candidate;
    for t in 0..=proposal.input {
        let old = source.at(t).map_err(Error::msg)?;
        let new = variant.at(t).map_err(Error::msg)?;
        ensure!(old == new, "Input changed at {t}");
        let (ea, ca) = a.inspect(old).map_err(Error::msg)?;
        let (eb, cb) = b.inspect(new).map_err(Error::msg)?;
        if t < proposal.input {
            ensure!(
                ea == eb && decisions(&ca).eq(decisions(&cb)),
                "Decision changed at input {t}"
            );
            continue;
        }
        let other = |(h, _): &(Hit, Decision)| h.attacker != target.attacker;
        ensure!(
            decisions(&ca)
                .filter(other)
                .eq(decisions(&cb).filter(other)),
            "Another attack changed at input {t}"
        );
        let next = cb
            .into_iter()
            .find(|c| c.candidate == target)
            .context("Selected check disappeared")?;
        let mut moved = proposal.before.weapon;
        moved.at[1] += proposal.by;
        ensure!(
            next.result == Decision::Hit
                && next.weapon == moved
                && next.hurt == proposal.before.hurt
                && eb.combat.is_some_and(|e| e.strikes.contains(&target)),
            "Expected the corrected blade to hit the requested zone"
        );
        return Ok(next);
    }
    anyhow::bail!("Missing target input")
}
