//! The complete checkpoint response is also the input to resume.
use super::{Fault, Scenario, decode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use taktvale_action::Arena;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Document {
    api: u8,
    status: String,
    checkpoint: Checkpoint,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    version: u8,
    tick: u32,
    scenario: Scenario,
    state: Vec<u8>,
    sha256: String,
}

impl Checkpoint {
    fn digest(&self) -> String {
        let mut hash = Sha256::new();
        hash.update([self.version]);
        hash.update(self.tick.to_le_bytes());
        hash.update(&self.state);
        hash.update(serde_json::to_vec(&self.scenario).unwrap());
        format!("{:x}", hash.finalize())
    }
}

pub fn create(case: Scenario, tick: u32) -> Result<(u8, Value), Fault> {
    if tick > case.ticks {
        return Err(Fault::new("invalid_tick"));
    }
    let (_, frames) = case.simulate()?;
    let arena = if tick == 0 {
        frames[0].before
    } else {
        frames[tick as usize - 1].after
    };
    let mut checkpoint = Checkpoint {
        version: 1,
        tick,
        scenario: case,
        state: arena.save().to_vec(),
        sha256: String::new(),
    };
    checkpoint.sha256 = checkpoint.digest();
    Ok((0, json!({"checkpoint":checkpoint})))
}

pub fn resume(bytes: &[u8]) -> Result<(u8, Value), Fault> {
    let doc: Document = decode(bytes, "invalid_checkpoint")?;
    let c = doc.checkpoint;
    if doc.api != 1 || c.version != 1 {
        return Err(Fault::new("unsupported_version"));
    }
    if doc.status != "ok"
        || c.tick > c.scenario.ticks
        || c.state.len() != taktvale_action::SAVE_BYTES
    {
        return Err(Fault::new("invalid_checkpoint"));
    }
    if c.sha256 != c.digest() {
        return Err(Fault::new("checkpoint_checksum"));
    }
    let arena = Arena::load(&c.state).map_err(|_| Fault::new("invalid_checkpoint"))?;
    let (goals, frames) = c.scenario.simulate_with(Some((c.tick, arena)))?;
    Ok(c.scenario.trace(goals, frames))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn document(tick: u32) -> Document {
        let (_, value) = create(Scenario::parse(crate::SAMPLE.as_bytes()).unwrap(), tick).unwrap();
        serde_json::from_value(json!({"api":1,"status":"ok","checkpoint":value["checkpoint"]}))
            .unwrap()
    }

    fn error(d: &Document) -> &'static str {
        resume(&serde_json::to_vec(d).unwrap()).unwrap_err().code
    }

    #[test]
    fn reject_wrong_versions_damage_and_valid_but_unreachable_saves() {
        let mut d = document(2);
        d.checkpoint.version = 2;
        assert_eq!(error(&d), "unsupported_version");
        d.checkpoint.version = 1;
        d.checkpoint.scenario.goals[0].hp = 42;
        assert_eq!(error(&d), "checkpoint_checksum");
        d.checkpoint.state[50] ^= 1;
        d.checkpoint.sha256 = d.checkpoint.digest();
        assert_eq!(error(&d), "invalid_checkpoint");
        for tick in [0, 2, 6] {
            let mut d = document(tick);
            d.checkpoint.state = document(1).checkpoint.state;
            d.checkpoint.sha256 = d.checkpoint.digest();
            assert_eq!(error(&d), "checkpoint_mismatch");
        }
        let mut d = document(0);
        d.checkpoint.scenario.content = super::super::Content::Tuned {
            version: 2,
            enemy: taktvale_action::Id(2, 1),
            windup: 8,
        };
        d.checkpoint.sha256 = d.checkpoint.digest();
        assert_eq!(error(&d), "checkpoint_mismatch");
    }
}
