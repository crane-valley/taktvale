use serde_json::{Value, json};
use taktvale_action::frontier::{Journal, crew::Recording};
use taktvale_expedition::Result;

pub fn compare(a: &Recording, b: &Recording) -> Result<Value> {
    let (left, right) = (a.local(), b.local());
    if left.mission != right.mission {
        return Err("mission_mismatch");
    }
    let difference =
        |input: u32, field: &str| json!({"version":1,"matches":false,"input":input,"field":field});
    let mut one = Journal::new(left.mission.clone())?;
    let mut two = Journal::new(right.mission.clone())?;
    let mut probes = 0u64;
    for t in 0..left.tick.min(right.tick) {
        let (x, y) = (left.at(t)?, right.at(t)?);
        if x != y {
            return Ok(difference(t, "commands"));
        }
        let (events, checks) = one.inspect(x)?;
        let (other, against) = two.inspect(y)?;
        let (g, h) = (one.game(), two.game());
        let mismatch = if events != other {
            "events"
        } else if checks != against {
            "contacts"
        } else if g.state() != h.state() {
            "expedition"
        } else if g.hunt().state() != h.hunt().state() {
            "encounter"
        } else if g.wildlife().digest() != h.wildlife().digest() {
            "wildlife"
        } else if g.trace() != h.trace() {
            "trace"
        } else {
            probes += checks.len() as u64;
            continue;
        };
        return Ok(difference(t, mismatch));
    }
    if left.tick != right.tick {
        return Ok(difference(left.tick.min(right.tick), "end"));
    }
    if a != b {
        return Ok(difference(0, "recording"));
    }
    if &one.save() != left || &two.save() != right {
        return Err("inspection_diverged");
    }
    Ok(
        json!({"version":1,"matches":true,"ticks":left.tick,"checks":probes,
        "mission":left.source,"state":left.state,"trace":left.trace}),
    )
}
