mod construction;
mod freight;
mod guest;
mod observe;
mod party;
mod project;
mod race;
mod roles;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod tests;
mod tour;

pub use crate::event::{Event, decode_input, encode_input};
use crate::*;
pub use construction::Construction;
pub use freight::{Delivery, Depot, Shipment};
pub use guest::{Guest, News, Update};
pub use observe::{SCOPE, Snapshot};
pub use party::Host;
pub use race::Race;
pub use roles::{Clock, Outcome, Role};
use sha2::{Digest, Sha256};
use std::io;
use taktvale_host::{invalid, journal::Journal};
pub use tour::Tour;

pub type Store = Journal<Camp>;

fn json(value: &impl Serialize) -> io::Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| invalid("Settlement serialization failed"))
}

pub fn found(map: &Map) -> io::Result<Store> {
    Journal::new(json(map)?)
}

fn receipts(camp: &Camp) -> impl Iterator<Item = Event> {
    camp.progress().into_iter().flat_map(|account| {
        (account.acknowledged + 1..=account.highest)
            .map(move |n| Event::Input(Input::Ack(Key(account.player, account.generation, n))))
    })
}

pub trait Village: Sized {
    fn camp(&self) -> &Camp;
    fn cursor(&self) -> u64;
    fn view(&self) -> serde_json::Value;
    fn confirm(&self, tip: &str) -> Result<(), &'static str>;
    fn step(&mut self, tip: &str, input: Input) -> io::Result<Reply>;
    fn notify(&mut self, tip: &str, limit: usize) -> io::Result<usize>;
    fn run_plan(&mut self, plan: &Plan, stop: usize) -> io::Result<()>;
    fn plan(&self) -> io::Result<Plan>;
    fn preview_extension(&self, spec: brief::Extension)
    -> Result<Construction<'_>, brief::Blocked>;
}

impl Village for Store {
    fn camp(&self) -> &Camp {
        self.world()
    }

    fn cursor(&self) -> u64 {
        self.position().at
    }

    fn view(&self) -> serde_json::Value {
        serde_json::json!({"storage":3,"cursor":self.cursor(),"tip":self.tip(),
            "requires_reopen":self.ready().is_err(),"world":self.camp().view()})
    }

    fn confirm(&self, tip: &str) -> Result<(), &'static str> {
        self.ready().map_err(|_| "reopen_settlement")?;
        if tip != self.tip() {
            return Err("settlement_changed");
        }
        Ok(())
    }

    fn step(&mut self, tip: &str, input: Input) -> io::Result<Reply> {
        self.confirm(tip).map_err(invalid)?;
        let mut replies = self.append(&[Event::Input(input)])?;
        Ok(replies.remove(0))
    }

    fn notify(&mut self, tip: &str, limit: usize) -> io::Result<usize> {
        self.confirm(tip).map_err(invalid)?;
        if !(1..=HISTORY).contains(&limit) {
            return Err(invalid("Invalid notification limit"));
        }
        let inputs: Vec<_> = receipts(self.camp()).take(limit).collect();
        self.append(&inputs)?;
        Ok(inputs.len())
    }

    fn run_plan(&mut self, plan: &Plan, stop: usize) -> io::Result<()> {
        self.ready()?;
        if self.camp().map() != &plan.map
            || plan.inputs.len() > MAX_ACTIONS
            || stop > plan.inputs.len()
            || (stop as u64) < self.cursor()
            || !plan.inputs.iter().all(Input::valid)
            || json(plan)?.len() > MAX_BYTES
        {
            return Err(invalid("Incompatible settlement plan"));
        }
        let inputs: Vec<_> = plan.inputs[..stop]
            .iter()
            .copied()
            .map(Event::Input)
            .collect();
        let cursor = self.cursor() as usize;
        if !self.history().eq(inputs[..cursor].iter().copied()) {
            return Err(invalid("Different settlement input history"));
        }
        self.append(&inputs[cursor..])?;
        Ok(())
    }

    fn plan(&self) -> io::Result<Plan> {
        if self.cursor() > MAX_ACTIONS as u64 {
            return Err(invalid("This history is too long for a plan"));
        }
        let inputs = self
            .history()
            .map(|event| match event {
                Event::Input(input) => Ok(input),
                Event::Freight(_) => Err(invalid("A plan cannot hold a campaign exchange")),
            })
            .collect::<io::Result<_>>()?;
        Ok(Plan {
            map: self.camp().map().clone(),
            inputs,
        })
    }

    fn preview_extension(
        &self,
        spec: brief::Extension,
    ) -> Result<Construction<'_>, brief::Blocked> {
        Construction::new(self, &spec)
    }
}
