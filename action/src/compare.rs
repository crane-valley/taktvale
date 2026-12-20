//! Compare recorded data without constructing a live arena from untrusted state.

use crate::scenario::{Content, Fault, MAX_TICKS, decode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{Command, Event, Id, SLOTS, Side};

pub const SCHEMA: &str = include_str!("../compare.schema.json");
pub const MAX_BYTES: u64 = 524_288;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    expected: Trace,
    observed: Trace,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    api: u8,
    format: u8,
    rules: u8,
    content: Content,
    status: String,
    ticks: u32,
    frames: Vec<RecordedFrame>,
    goals: Vec<Goal>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Goal {
    actor: Id,
    expected: u8,
    observed: u8,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RecordedFrame {
    before: Snapshot,
    after: Snapshot,
    commands: Vec<Command>,
    events: Vec<Event>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    tick: u32,
    slots: [Slot; SLOTS],
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Slot {
    generation: u16,
    fighter: Option<Fighter>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Fighter {
    side: Side,
    x: u8,
    y: u8,
    hp: u8,
    dodge_until: u32,
    attack: Option<Attack>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Attack {
    start: u32,
    hit: [Option<u16>; SLOTS],
}

impl Snapshot {
    fn side(&self, actor: Id) -> Option<Side> {
        let slot = self.slots.get(usize::from(actor.0))?;
        slot.fighter
            .as_ref()
            .filter(|_| slot.generation == actor.1)
            .map(|f| f.side)
    }
}

impl Trace {
    fn validate(&self, field: &str) -> Result<(), Fault> {
        let error = |code| Fault::at(code, field);
        self.content.validate()?;
        if (self.api, self.format, self.rules) != (1, 1, 1) {
            return Err(error("unsupported_version"));
        }
        if !(1..=MAX_TICKS).contains(&self.ticks) || self.frames.len() != self.ticks as usize {
            return Err(error("incomplete_trace"));
        }
        let initial = &self.frames[0].before;
        if let Content::Tuned { enemy, .. } = self.content
            && initial.side(enemy) != Some(Side::Enemy)
        {
            return Err(error("invalid_enemy"));
        }
        let mut failed = false;
        if !(1..=SLOTS).contains(&self.goals.len())
            || self.goals.windows(2).any(|g| g[0].actor >= g[1].actor)
        {
            return Err(error("invalid_goals"));
        }
        for g in &self.goals {
            let mismatch = g.expected != g.observed;
            if initial.side(g.actor).is_none()
                || g.status != if mismatch { "failed" } else { "passed" }
                || g.code.as_deref() != mismatch.then_some("hp_mismatch")
            {
                return Err(error("invalid_goals"));
            }
            failed |= mismatch;
        }
        if self.status != if failed { "failed" } else { "ok" } {
            return Err(error("invalid_trace"));
        }
        for (t, f) in self.frames.iter().enumerate() {
            if f.before.tick != t as u32
                || f.after.tick != t as u32 + 1
                || f.commands.len() > SLOTS
                || f.events.len() > SLOTS * SLOTS
                || f.commands.windows(2).any(|p| p[0].actor >= p[1].actor)
                || f.commands.iter().any(|c| f.before.side(c.actor).is_none())
                || f.events.iter().any(|e| match e {
                    Event::Death(id) => f.before.side(*id).is_none(),
                    Event::Hit(h) => {
                        f.before.side(h.attacker).is_none() || f.before.side(h.target).is_none()
                    }
                })
            {
                return Err(Fault::at("invalid_frame", &format!("{field}.frames[{t}]")));
            }
        }
        Ok(())
    }
}

fn command(frame: &RecordedFrame, slot: usize, side: Side) -> Option<&Command> {
    frame
        .commands
        .iter()
        .find(|c| usize::from(c.actor.0) == slot && frame.before.side(c.actor) == Some(side))
}

// The two snapshots have fixed keys and array lengths. Only descend into equal shapes.
fn field_diff(mut path: String, a: &Value, b: &Value) -> (String, Value, Value) {
    match (a, b) {
        (Value::Object(left), Value::Object(right)) => {
            for (key, value) in left {
                if value != &right[key] {
                    path.push_str(&format!("/{key}"));
                    return field_diff(path, value, &right[key]);
                }
            }
        }
        (Value::Array(left), Value::Array(right)) => {
            for (i, (x, y)) in left.iter().zip(right).enumerate() {
                if x != y {
                    path.push_str(&format!("/{i}"));
                    return field_diff(path, x, y);
                }
            }
        }
        _ => {}
    }
    (path, a.clone(), b.clone())
}

fn state_diff(a: &Snapshot, b: &Snapshot, tick: u32, phase: &str) -> Option<Value> {
    let (i, (x, y)) = a
        .slots
        .iter()
        .zip(&b.slots)
        .enumerate()
        .find(|(_, (x, y))| x != y)?;
    let (path, expected, observed) = field_diff(format!("/slots/{i}"), &json!(x), &json!(y));
    Some(json!({
        "tick":tick, "phase":phase, "state_tick":a.tick, "path":path,
        "expected_id":Id(i as u8,x.generation), "observed_id":Id(i as u8,y.generation),
        "expected":expected, "observed":observed
    }))
}

pub fn compare(data: &[u8]) -> Result<(u8, Value), Fault> {
    let Pair { expected, observed } = decode(data, "invalid_comparison")?;
    expected.validate("expected")?;
    observed.validate("observed")?;

    let mut input = None;
    let mut decision = None;
    let mut state = None;
    let mut event = None;
    let mut outcome = (expected.content != observed.content).then_some(("content_changed", 0));
    for (a, b) in expected.frames.iter().zip(&observed.frames) {
        let tick = a.before.tick;
        let before_changed = a.before != b.before;
        state = state
            .or_else(|| state_diff(&a.before, &b.before, tick, "before"))
            .or_else(|| state_diff(&a.after, &b.after, tick, "after"));
        for (side, first) in [(Side::Player, &mut input), (Side::Enemy, &mut decision)] {
            if first.is_some() {
                continue;
            }
            for slot in 0..SLOTS {
                let x = command(a, slot, side);
                let y = command(b, slot, side);
                if x != y {
                    *first = Some(json!({"tick":tick,"slot":slot,"expected":x,"observed":y}));
                    break;
                }
            }
        }
        if event.is_none() {
            for index in 0..a.events.len().max(b.events.len()) {
                let x = a.events.get(index);
                let y = b.events.get(index);
                if x != y {
                    event = Some(json!({"tick":tick,"index":index,"expected":x,"observed":y}));
                    break;
                }
            }
        }
        // Later input changes must not hide an earlier divergence under equal inputs.
        if outcome.is_none() {
            outcome = if before_changed && tick == 0 {
                Some("initial_state_changed")
            } else if before_changed {
                Some("divergence")
            } else if input.is_some() {
                Some("input_changed")
            } else if decision.is_some() || state.is_some() || event.is_some() {
                Some("divergence")
            } else {
                None
            }
            .map(|class| (class, tick));
        }
    }
    if outcome.is_none() && expected.ticks != observed.ticks {
        outcome = Some(("duration_changed", expected.ticks.min(observed.ticks)));
    }
    let classification = outcome.map_or("identical", |(class, _)| class);
    let mut result = json!({
        "classification": classification, "first_tick": outcome.map(|(_,tick)|tick),
        "ticks":{"expected":expected.ticks,"observed":observed.ticks},
        "goals_equal":expected.goals==observed.goals,
        "first":{"input":input,"decision":decision,"state":state,"event":event}
    });
    if expected.content != observed.content {
        result["content"] = json!({"expected":expected.content, "observed":observed.content});
    }
    Ok((if outcome.is_none() { 0 } else { 3 }, result))
}
