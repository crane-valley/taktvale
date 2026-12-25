//! A managed policy has one confirmation budget across both relays.
//! Pass durations, never clock readings, between independent processes.
use super::{Answer, MAX_AGE_MS, Result, agreement, invalid};
use serde::{Deserialize, Serialize};
use std::time::{Instant, SystemTime};

#[cfg(test)]
mod tests;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Timed<T> {
    pub age_ms: u64,
    pub value: T,
}

#[derive(Clone, Copy)]
pub(super) struct Age {
    instant: Instant,
    wall: SystemTime,
    upstream_ms: u64,
}

impl Age {
    pub fn start() -> Self {
        Self {
            instant: Instant::now(),
            wall: SystemTime::now(),
            upstream_ms: 0,
        }
    }

    pub fn including(self, upstream_ms: u64) -> Self {
        Self {
            upstream_ms,
            ..self
        }
    }

    fn at(self, instant: Instant, wall: SystemTime) -> Option<u64> {
        // Some monotonic clocks stop during suspend. Count the longer
        // interval, round up and reject a backward wall clock.
        let elapsed = instant
            .checked_duration_since(self.instant)?
            .max(wall.duration_since(self.wall).ok()?);
        let ms = u64::try_from(elapsed.as_nanos().div_ceil(1_000_000)).ok()?;
        self.upstream_ms
            .checked_add(ms)
            .filter(|&age| age < MAX_AGE_MS)
    }

    pub fn ms(self) -> Result<u64> {
        self.at(Instant::now(), SystemTime::now())
            .ok_or_else(|| invalid("management_confirmation_expired"))
    }
}

pub(super) fn majority(
    replies: [Option<Timed<Answer>>; 3],
    preferred: Option<usize>,
) -> Option<(Answer, Vec<usize>, usize, u64)> {
    let ages = replies
        .each_ref()
        .map(|r| r.as_ref().map_or(MAX_AGE_MS, |r| r.age_ms));
    let values = replies.map(|r| r.filter(|r| r.age_ms < MAX_AGE_MS).map(|r| r.value));
    let (answer, votes, selected) = agreement(values, preferred)?;
    // Only agreeing publishers count. One recent observation cannot
    // make a stale pair fresh, and one slow path cannot veto a fresh pair.
    let mut matching = [MAX_AGE_MS; 3];
    for &slot in &votes {
        matching[slot - 1] = ages[slot - 1];
    }
    matching.sort_unstable();
    Some((answer, votes, selected, matching[1]))
}
