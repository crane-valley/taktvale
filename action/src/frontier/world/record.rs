//! Versioned JSON around an unmodified expedition save.
use super::{Clock, Interval, Result, WorldAnchor, WorldJournal, WorldTick};
use crate::{
    frontier::{MAX_SAVE, Save},
    space3::Position,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MAX_WORLD_SAVE: usize = MAX_SAVE + 2048;
const VERSION: u8 = 1;
const DOMAIN: &[u8] = b"taktvale-emberford-world-v1\0";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    anchor: StoredAnchor,
    first_tick: String,
    expedition: Save,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredAnchor {
    region: [i32; 3],
    local: [u32; 3],
}

impl StoredAnchor {
    fn checked(&self) -> Result<WorldAnchor> {
        Position::from_parts(self.region, self.local)
            .map(WorldAnchor::new)
            .map_err(|_| "invalid_anchor")
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredInterval {
    clock: Clock,
    first_world: String,
    first_local: u32,
    end_local: u32,
}

impl From<Interval> for StoredInterval {
    fn from(Interval { clock, span }: Interval) -> Self {
        let inputs = span.local_inputs();
        Self {
            clock,
            first_world: span.first_world().0.to_string(),
            first_local: inputs.start.0,
            end_local: inputs.end.0,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldSave {
    version: u8,
    anchor: StoredAnchor,
    first_tick: String,
    world_tick: String,
    spans: Vec<StoredInterval>,
    expedition: Save,
    digest: String,
}

fn decimal(text: &str) -> Result<WorldTick> {
    let value = text.parse::<u64>().map_err(|_| "invalid_world_tick")?;
    if text != value.to_string() {
        return Err("invalid_world_tick");
    }
    Ok(WorldTick(value))
}

fn decode<T: serde::de::DeserializeOwned + Serialize>(bytes: &[u8]) -> Result<T> {
    if bytes.len() > MAX_WORLD_SAVE {
        return Err("input_limit");
    }
    let value: T = serde_json::from_slice(bytes).map_err(|_| "invalid_world_save")?;
    if serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| "invalid_world_save")?
        != serde_json::json!(&value)
    {
        return Err("invalid_world_save");
    }
    Ok(value)
}

impl WorldSave {
    fn checksum(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(DOMAIN);
        hash.update(
            serde_json::to_vec(&(
                self.version,
                &self.anchor,
                &self.first_tick,
                &self.world_tick,
                &self.spans,
                &self.expedition,
            ))
            .unwrap(),
        );
        format!("{:x}", hash.finalize())
    }

    /// Parse the envelope and check its version, limits and integrity before replay.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let saved: Self = decode(bytes)?;
        saved.check()?;
        Ok(saved)
    }

    fn check(&self) -> Result<()> {
        if self.version != VERSION {
            return Err("world_save_version");
        }
        self.anchor.checked()?;
        let first = decimal(&self.first_tick)?;
        let end = decimal(&self.world_tick)?;
        if first
            .0
            .checked_add(u64::from(self.expedition.tick))
            .ok_or("world_tick_overflow")?
            != end.0
        {
            return Err("clock_mismatch");
        }
        if self.spans.len() > 3 {
            return Err("clock_mismatch");
        }
        for span in &self.spans {
            decimal(&span.first_world)?;
        }
        if self.checksum() != self.digest {
            return Err("world_save_digest");
        }
        Ok(())
    }

    /// Verify every recorded input before publishing a resumable journal.
    pub fn verify(&self) -> Result<WorldJournal> {
        self.replay(|_, _| Ok(()))
    }

    /// Index accepted inputs privately. The clock and transcript must both pass before use.
    pub fn verify_with<T>(
        &self,
        mut index: T,
        mut observe: impl FnMut(&mut T, &super::Game, &super::Events),
    ) -> Result<(WorldJournal, T)> {
        let log = self.replay(|world, step| {
            if let Some(events) = step {
                observe(&mut index, world.game(), events);
            }
            Ok(())
        })?;
        Ok((log, index))
    }

    #[cfg(taktvale_suite)]
    pub(super) fn digest(&self) -> &str {
        &self.digest
    }

    // Observations stay private until the entire tape, including its suffix,
    // has passed the ordinary state, transcript and clock checks.
    pub(super) fn replay(
        &self,
        mut observe: impl FnMut(&WorldJournal, Option<&super::Events>) -> Result<()>,
    ) -> Result<WorldJournal> {
        self.check()?;
        let mut world = WorldJournal::new(
            self.expedition.begin_replay()?,
            self.anchor.checked()?,
            decimal(&self.first_tick)?,
        )?;
        observe(&world, None)?;
        for t in 0..self.expedition.tick {
            let events = world.step(self.expedition.at(t)?)?;
            observe(&world, Some(&events))?;
        }
        self.expedition.check_replay(world.local())?;
        if world.stored_intervals()? != self.spans {
            return Err("clock_mismatch");
        }
        Ok(world)
    }

    /// Compact receipt for a verified checkpoint, without copying the mission or input lanes.
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "version":self.version, "anchor":self.anchor, "first_tick":self.first_tick,
            "world_tick":self.world_tick, "spans":self.spans, "digest":self.digest
        })
    }

    pub fn expedition(&self) -> &Save {
        &self.expedition
    }
}

impl WorldJournal {
    /// Explicitly place an existing expedition prefix. No default origin is
    /// inferred when an old save is accidentally passed to the world reader.
    pub fn place(bytes: &[u8]) -> Result<Self> {
        let request: Placement = decode(bytes)?;
        let anchor = request.anchor.checked()?;
        let first = decimal(&request.first_tick)?;
        Self::new(request.expedition.verify()?, anchor, first)
    }

    fn stored_intervals(&self) -> Result<Vec<StoredInterval>> {
        Ok(self
            .intervals()?
            .into_iter()
            .map(StoredInterval::from)
            .collect())
    }

    pub fn save(&self) -> Result<WorldSave> {
        let origin = self.anchor.origin();
        let mut saved = WorldSave {
            version: VERSION,
            anchor: StoredAnchor {
                region: origin.region(),
                local: origin.local(),
            },
            first_tick: self.first_tick.0.to_string(),
            world_tick: self.world_tick().0.to_string(),
            spans: self.stored_intervals()?,
            expedition: self.journal.save(),
            digest: String::new(),
        };
        saved.digest = saved.checksum();
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontier::{Journal, Mission, SAMPLE};

    #[test]
    fn a_consistent_checksum_cannot_replace_replay_or_validate_forged_intervals() {
        let mut journal = Journal::new(Mission::read(SAMPLE.as_bytes()).unwrap()).unwrap();
        for _ in 0..902 {
            journal.step(journal.game().scripted()).unwrap();
        }
        let origin = WorldAnchor::new(Position::new([0; 3]).unwrap());
        let world = WorldJournal::new(journal, origin, WorldTick(42)).unwrap();
        let saved = world.save().unwrap();
        let check = |mut forged: WorldSave| {
            forged.digest = forged.checksum();
            let bytes = serde_json::to_vec(&forged).unwrap();
            WorldSave::read(&bytes).unwrap().verify().err()
        };
        let mut forged = saved.clone();
        forged.spans[0].end_local -= 1;
        forged.spans[1].first_world = "942".into();
        forged.spans[1].end_local += 1;
        assert_eq!(check(forged), Some("clock_mismatch"));
        let mut forged = saved.clone();
        forged.spans[1].clock = Clock::Wildlife;
        assert_eq!(check(forged), Some("clock_mismatch"));
        let mut forged = saved.clone();
        forged.spans[1].first_local = 1;
        assert_eq!(check(forged), Some("clock_mismatch"));
        let mut forged = saved.clone();
        forged.spans.pop();
        assert_eq!(check(forged), Some("clock_mismatch"));
        let mut forged = saved;
        forged.expedition.trace = "0".repeat(64);
        assert_eq!(check(forged), Some("replay_diverged"));
    }
}
