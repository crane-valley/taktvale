//! Optional hand-carried stock. Only timber delivered to the depot can be spent.
use super::*;

#[cfg(test)]
mod tests;

pub const CARRY_LIMIT: u16 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hauling {
    pub depot: Point,
}

impl Hauling {
    pub(super) fn validate(self, floor: Solid, space: &Space) -> io::Result<()> {
        if self.depot[1] != 0
            || [0, 2]
                .into_iter()
                .any(|i| !(floor.min[i]..floor.max[i]).contains(&self.depot[i]))
            || !space
                .spawn(self.depot)
                .is_ok_and(|b| b.support() == Some(floor.id))
        {
            return Err(invalid(
                "Expected a clear timber depot on the crossing floor",
            ));
        }
        Ok(())
    }

    pub(super) fn reaches(self, feet: Point) -> bool {
        survival::within(feet, self.depot, REACH)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Freight {
    pub at_log: u16,
    pub carried: [u16; 4],
}

impl Freight {
    pub(super) fn haul(
        &mut self,
        rule: Hauling,
        log: Solid,
        supplies: &mut Supplies,
        index: usize,
        feet: Point,
    ) -> Outcome {
        let load = &mut self.carried[index];
        let outcome = if *load == 0 {
            if supplies.felled_by.is_none() {
                return Outcome::NoLog;
            }
            if !close(feet, log) {
                return Outcome::TooFar;
            }
            if self.at_log == 0 {
                return Outcome::EmptyLog;
            }
            *load = CARRY_LIMIT.min(self.at_log);
            self.at_log -= *load;
            Outcome::PickedUp {
                count: *load,
                at_log: self.at_log,
            }
        } else {
            if !rule.reaches(feet) {
                return Outcome::TooFar;
            }
            let count = std::mem::take(load);
            // A single committed tree supplies every bundle, including this one.
            supplies.timber += count;
            Outcome::Deposited {
                count,
                timber: supplies.timber,
            }
        };
        supplies.revision += 1;
        outcome
    }
}
