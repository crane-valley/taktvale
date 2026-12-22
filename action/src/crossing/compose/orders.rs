//! Compress actual controller rows while keeping action presses distinct.
use super::super::plan::{MAX_RUN, Order};
use super::*;

#[derive(Default)]
pub(super) struct Schedule {
    last: [Option<usize>; 4],
    orders: Vec<Order>,
    rows: Vec<[Action; 4]>,
}

impl Schedule {
    pub(super) fn add(&mut self, tick: u32, row: [Action; 4]) -> bool {
        let new: [bool; 4] = std::array::from_fn(|i| {
            let action = row[i];
            action != Action::Wait
                && (action.one_shot()
                    || !self.last[i].is_some_and(|index| {
                        let prior = &self.orders[index];
                        prior.tick + prior.count == tick
                            && prior.count < MAX_RUN
                            && prior.action == action
                    }))
        });
        // A limit must never leave a partial row, even if an earlier seat could extend a run.
        if self.orders.len() + new.iter().filter(|&&v| v).count() > MAX_ORDERS {
            return false;
        }
        self.rows.resize(tick as usize, [Action::Wait; 4]);
        self.rows.push(row);
        for (i, action) in row.into_iter().enumerate() {
            if new[i] {
                self.last[i] = Some(self.orders.len());
                self.orders.push(Order {
                    tick,
                    seat: i as u8 + 1,
                    action,
                    count: 1,
                });
            } else if action != Action::Wait {
                self.orders[self.last[i].expect("an extension has a prior order")].count += 1;
            }
        }
        true
    }

    pub(super) fn replay(&self, game: &Game<'_>) -> io::Result<Value> {
        let mut plan = serde_json::to_value(&game.mission.plan)?;
        plan["orders"] = json!(self.orders);
        let compiled = Mission::read(&serde_json::to_vec(&plan)?)?;
        if !compiled.turns.starts_with(&self.rows)
            || compiled.turns[self.rows.len()..]
                .iter()
                .any(|row| *row != [Action::Wait; 4])
        {
            return Err(invalid("Compiled crossing inputs diverged"));
        }
        let mut check = Record::new(&compiled)?;
        check.advance_to(game.tick)?;
        if check.state() != game.state() {
            return Err(invalid("Compiled crossing orders diverged"));
        }
        let mut report = compiled.audit()?;
        report["crossing"] = plan;
        Ok(report)
    }
}

#[test]
fn keep_rows_atomic_when_the_output_limit_is_hit() {
    let mut s = Schedule::default();
    for tick in 0..MAX_ORDERS as u32 - 1 {
        assert!(s.add(
            tick,
            [Action::Fell, Action::Wait, Action::Wait, Action::Wait]
        ));
    }
    assert!(s.add(
        MAX_ORDERS as u32 - 1,
        [Action::West, Action::Wait, Action::Wait, Action::Wait]
    ));
    assert!(!s.add(
        MAX_ORDERS as u32,
        [Action::West, Action::Build, Action::Wait, Action::Wait]
    ));
    assert_eq!(s.orders.len(), MAX_ORDERS);
    assert_eq!(s.rows.len(), MAX_ORDERS);
    assert_eq!(s.orders.last().unwrap().count, 1);
}
