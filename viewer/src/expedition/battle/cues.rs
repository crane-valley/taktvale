use super::{setup, streak::Contact, units};
use crate::{
    director::{self, Anchors},
    math::V,
};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use taktvale_action::{hunt::Decision, party::Timeline};

pub fn anchors(t: &Timeline, impacts: impl Iterator<Item = V>) -> Anchors {
    let h = t.hunt();
    let s = h.state();
    let tick = t.boundary().saturating_sub(1);
    let mut out = Anchors::new();
    for (i, p) in impacts.enumerate() {
        out.insert(format!("hit{}", i + 1), p);
    }
    if s.boss.hp > 0 || t.last().defeat {
        for (i, member) in s.members.iter().enumerate() {
            if let Some(sample) = h.blade(member, tick) {
                out.insert(format!("blade{}", i + 1), units(sample.volume.at));
            }
            if let Some(sample) = h.hazard(s.boss, tick, member.body.feet().world()) {
                out.insert(format!("hazard{}", i + 1), units(sample.volume.at));
            }
        }
    }
    out
}

fn report(
    first: u32,
    count: u32,
    spec: taktvale_action::hunt::Script,
    tape: Option<&Timeline>,
) -> Result<Value> {
    ensure!(
        (1..=120).contains(&count),
        "Choose a scan length from 1 through 120"
    );
    let len = tape.map_or(spec.ticks, Timeline::boundary);
    ensure!(
        first < len && count <= len - first,
        "Requested ticks outside the encounter or recording"
    );
    let mut t = Timeline::new(spec)?;
    let mut frames = Vec::new();
    for tick in 0..first + count {
        let orders = if let Some(tape) = tape {
            tape.orders(tick)?
        } else {
            t.hunt().scripted()
        };
        if tick < first {
            t.commit(orders)?;
            continue;
        }
        let checks = t.commit_inspected(orders)?;
        let hits = checks
            .iter()
            .filter(|c| c.result == Decision::Hit)
            .collect::<Vec<_>>();
        let extra = anchors(&t, hits.iter().map(|c| Contact::new(c).point));
        let events = t.last();
        let overlaps = hits
            .iter()
            .enumerate()
            .map(|(i, check)| {
                json!({
                    "anchor":format!("hit{}",i+1),"check":check
                })
            })
            .collect::<Vec<_>>();
        frames.push(json!({
            "tick":tick,"anchors":director::bindings(&extra),"hits":overlaps,
            "defeat":events.defeat,"dodges":events.dodges,
            "already_hit":checks.iter().filter(|c|c.result==Decision::AlreadyHit).count(),
            "evaded":checks.iter().filter(|c|c.result==Decision::Dodged).count()
        }));
    }
    Ok(json!({"version":1,"first":first,"count":count,
        "encounter":t.hunt().script().digest(),"trace":t.digest(),"frames":frames}))
}

pub fn run(args: &[String]) -> Result<()> {
    let [start, n, tail @ ..] = args else {
        bail!("Expected cues FIRST COUNT [--scene FILE | --replay FILE]")
    };
    let first = start.parse()?;
    let count = n.parse()?;
    let (spec, tape) = match tail {
        [] => (setup(None)?, None),
        [op, path] if op == "--scene" => (setup(Some(path))?, None),
        [op, path] if op == "--replay" => {
            let t = Timeline::load(Path::new(path))?;
            (t.hunt().script().clone(), Some(t))
        }
        _ => bail!("Expected at most one scene or replay"),
    };
    let line = serde_json::to_vec(&report(first, count, spec, tape.as_ref())?)?;
    ensure!(line.len() < 512 * 1024, "Cue scan exceeds the output limit");
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    out.write_all(&line)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_follows_the_supplied_prefix_and_rejects_partial_ranges() -> Result<()> {
        let spec = setup(None)?;
        let mut tape = Timeline::new(spec.clone())?;
        for _ in 0..119 {
            tape.commit(tape.hunt().scripted())?;
        }
        let result = report(63, 56, spec.clone(), None)?;
        assert_eq!(result, report(63, 56, spec.clone(), Some(&tape))?);
        assert_eq!(result["trace"], tape.digest());
        let frames = &result["frames"];
        assert_eq!(frames[0]["hits"][0]["check"]["candidate"]["damage"], 13);
        assert!(frames[0]["anchors"]["blade2"].is_array());
        assert!(frames[0]["anchors"]["hit1"].is_array());
        assert!(frames[1]["hits"].as_array().unwrap().is_empty());
        assert_eq!(frames[0]["hits"][0]["check"]["candidate"]["attacker"], 1);
        assert_eq!(frames[23]["hits"][0]["check"]["candidate"]["damage"], 42);
        assert!(frames[3]["anchors"]["hit1"].is_null());
        assert!(frames[1]["already_hit"].as_u64().unwrap() > 0);
        assert!(frames[55]["anchors"]["hazard1"].is_array());
        assert!(frames[23]["anchors"]["hit2"].is_array());
        for (start, len) in [(0, 0), (0, 121), (119, 1), (118, 2), (u32::MAX, 2)] {
            assert!(report(start, len, spec.clone(), Some(&tape)).is_err());
        }
        Ok(())
    }
}
