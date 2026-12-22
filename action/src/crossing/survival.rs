//! A crossing can spend the timber left after construction to keep its party warm.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Survival {
    pub hearth: Point,
    pub radius: i64,
    pub cold_from: u32,
    pub pulse_ticks: u32,
    pub fuel_ticks: u32,
    pub warmth_max: u8,
}

pub const MAX_RADIUS: i64 = 8 * METRE;

impl Survival {
    pub(super) fn validate(self, ticks: u32, floor: Solid, space: &Space) -> io::Result<()> {
        if self.cold_from >= ticks
            || !(1..=MAX_TICKS).contains(&self.pulse_ticks)
            || !(1..=MAX_TICKS).contains(&self.fuel_ticks)
            || !(1..=MAX_RADIUS).contains(&self.radius)
            || self.warmth_max == 0
            || self.hearth[1] != 0
            || [0, 2]
                .into_iter()
                .any(|i| !(floor.min[i]..floor.max[i]).contains(&self.hearth[i]))
            || !space
                .spawn(self.hearth)
                .is_ok_and(|b| b.support() == Some(floor.id))
        {
            return Err(invalid(
                "Expected bounded cold and fuel settings and a clear hearth on the crossing floor",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fire {
    pub tended_by: Option<u8>,
    pub burn_until: u32,
    pub warmth: [u8; 4],
    pub exposed_at: [Option<u32>; 4],
}

pub(super) fn within(point: Point, centre: Point, radius: i64) -> bool {
    let dx = point[0] - centre[0];
    let dz = point[2] - centre[2];
    dx.abs() <= radius && dz.abs() <= radius && dx * dx + dz * dz <= radius * radius
}

impl Fire {
    pub(super) fn new(rule: Survival) -> Self {
        Self {
            tended_by: None,
            burn_until: 0,
            warmth: [rule.warmth_max; 4],
            exposed_at: [None; 4],
        }
    }

    pub fn lit(&self, tick: u32) -> bool {
        tick < self.burn_until
    }

    pub(super) fn tend(
        &mut self,
        rule: Survival,
        supplies: &mut Supplies,
        tick: u32,
        seat: u8,
        feet: Point,
    ) -> Outcome {
        if supplies.built_by.is_none() {
            return Outcome::NeedsShelter;
        }
        if !within(feet, rule.hearth, REACH) {
            return Outcome::TooFar;
        }
        if self.lit(tick) {
            return Outcome::AlreadyLit;
        }
        let Some(left) = supplies.timber.checked_sub(1) else {
            return Outcome::MissingTimber;
        };
        supplies.timber = left;
        supplies.revision += 1;
        self.burn_until = tick + rule.fuel_ticks;
        self.tended_by = Some(seat);
        Outcome::Tended {
            timber: left,
            burn_until: self.burn_until,
        }
    }

    pub(super) fn pulse(&mut self, rule: Survival, tick: u32, players: &[Body; 4]) {
        if tick < rule.cold_from || !(tick - rule.cold_from).is_multiple_of(rule.pulse_ticks) {
            return;
        }
        for (i, body) in players.iter().enumerate() {
            self.warmth[i] =
                if self.lit(tick) && within(body.feet().world(), rule.hearth, rule.radius) {
                    self.warmth[i].saturating_add(1).min(rule.warmth_max)
                } else {
                    self.warmth[i].saturating_sub(1)
                };
            if self.warmth[i] == 0 {
                self.exposed_at[i].get_or_insert(tick);
            }
        }
    }
}

#[cfg(test)]
mod tests;
