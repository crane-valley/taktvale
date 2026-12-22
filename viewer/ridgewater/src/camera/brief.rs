//! Match one field assignment against confirmed observations.
use super::*;
use std::collections::BTreeMap;
use taktvale_action::wilds::{MAX_STEPS, Motion};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    version: u8,
    kind: Kind,
    subject: Option<u64>,
    radius_m: u8,
    min_gap_ticks: u32,
    shots: Vec<Shot>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shot {
    motion: Motion,
    from: Option<u32>,
    through: Option<u32>,
}

impl Shot {
    fn matches(&self, tick: u32, body: Actor) -> bool {
        body.body.motion == self.motion
            && self.from.unwrap_or(0) <= tick
            && tick <= self.through.unwrap_or(MAX_STEPS)
    }
}

#[derive(Default)]
struct Trail {
    ticks: Vec<u32>,
    initial_distance: i64,
}

impl Brief {
    pub fn read(data: &[u8]) -> Result<Self> {
        let shape: Value = serde_json::from_slice(data)?;
        ensure!(
            shape.is_object()
                && shape["shots"]
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_object)),
            "Use named fields for the brief and every shot"
        );
        let brief: Self = serde_json::from_slice(data)?;
        ensure!(
            brief.version == 1
                && (1..=37).contains(&brief.radius_m)
                && (1..=MAX_STEPS).contains(&brief.min_gap_ticks),
            "Expected version 1, radius_m 1..37 and min_gap_ticks 1..{MAX_STEPS}"
        );
        ensure!(
            (1..=8).contains(&brief.shots.len()),
            "Choose one to eight shots"
        );
        for (i, shot) in brief.shots.iter().enumerate() {
            let end = shot.through.unwrap_or(MAX_STEPS);
            ensure!(
                shot.from.unwrap_or(0) <= end && end <= MAX_STEPS,
                "Invalid range at /shots/{i}"
            );
        }
        Ok(brief)
    }

    fn eligible(&self, person: Actor, a: Actor) -> bool {
        a.body.kind == self.kind
            && self.subject.is_none_or(|id| a.body.id == id)
            && distance(person, a) <= (i64::from(self.radius_m) * 4096).pow(2)
    }
    fn due(&self, previous: Option<u32>, tick: u32) -> bool {
        previous.is_none_or(|p| tick >= p + self.min_gap_ticks)
    }

    pub fn compose(&self, film: &Recording) -> Result<Script> {
        let mut trails = BTreeMap::<u64, Trail>::new();
        let mut longest = 0;
        for view in film.views() {
            let tick = view.tick();
            let observer = actor(view, observer_id(film))?;
            let mut winner = None;
            for &a in view.actors() {
                if !self.eligible(observer, a) {
                    continue;
                }
                let id = a.body.id;
                let trail = trails.entry(id).or_default();
                // Only a minimum gap is allowed. Taking an earlier match can
                // never remove a later candidate from this subject's sequence.
                if !self.due(trail.ticks.last().copied(), tick)
                    || !self.shots[trail.ticks.len()].matches(tick, a)
                {
                    continue;
                }
                if trail.ticks.is_empty() {
                    trail.initial_distance = distance(observer, a)
                }
                trail.ticks.push(tick);
                longest = longest.max(trail.ticks.len());
                if trail.ticks.len() == self.shots.len() {
                    let rank = (trail.ticks[0], trail.initial_distance, id);
                    if winner.is_none_or(|b| rank < b) {
                        winner = Some(rank);
                    }
                }
            }
            if let Some((_, _, id)) = winner {
                return choose::follow(film, id, trails[&id].ticks.iter().copied().map(Ok));
            }
        }
        anyhow::bail!(
            "No single {:?} matched the brief. Longest prefix {longest} of {}, next /shots/{longest} ({:?})",
            self.kind,
            self.shots.len(),
            self.shots[longest].motion
        )
    }

    pub fn check(&self, film: &Recording, script: &Script, frames: &[Value]) -> Result<Value> {
        ensure!(
            self.shots.len() == script.cues.len() && frames.len() == self.shots.len(),
            "Expected {} shots in the field assignment",
            self.shots.len()
        );
        let subject = script.cues[0].subject;
        let mut last = None;
        let mut matched = Vec::new();
        for (i, (cue, shot)) in script.cues.iter().zip(&self.shots).enumerate() {
            let view = view_at(film, cue.tick)?;
            let who = actor(view, cue.subject)?;
            ensure!(
                cue.subject == subject && self.eligible(actor(view, observer_id(film))?, who),
                "Subject outside the assignment at /shots/{i}"
            );
            ensure!(
                self.due(last, cue.tick) && shot.matches(cue.tick, who),
                "Unexpected time or motion at /shots/{i}"
            );
            ensure!(
                frames[i]["framing"]["inside"] == true,
                "Body center outside the frame at /shots/{i}"
            );
            last = Some(cue.tick);
            matched.push(json!({"tick":cue.tick,"motion":who.body.motion}));
        }
        Ok(json!({"subject":subject,"kind":self.kind,"matched":matched}))
    }
}
