//! A closed settlement supplies one expedition. Only a final, replayed
//! delivery can change the storehouse, and only at its original revision.
use super::{Hash, Pending, Store, codec, image::Event, invalid, io};
use crate::camp::brief::{Blocked, Extension};
use crate::camp::{Camp, Id, Mode, Reply, STORAGE, Stock, Structure, chunk, weight};
use crate::frontier::{
    Supplies,
    campaign::{Book, Outpost, Progress},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exchange {
    storehouse: Id,
    sent: [u8; 3],
    returned: [u8; 3],
    journey: Hash,
}

fn materials(load: Supplies) -> [u8; 3] {
    [load.timber, load.stone, load.berries]
}

fn departure(camp: &Camp, storehouse: Id, sent: [u8; 3]) -> Result<(usize, Stock)> {
    let index = camp
        .buildings
        .iter()
        .position(|b| b.id == storehouse && b.kind == Structure::Storehouse)
        .ok_or("storehouse_required")?;
    let b = camp.buildings[index];
    if camp.zones[chunk(b.at) as usize].mode != Mode::Active {
        return Err("storehouse_inactive");
    }
    if camp.accounts.iter().any(|a| !a.waiting.is_empty()) {
        return Err("orders_pending");
    }
    if sent == [0; 3] {
        return Err("empty_depot");
    }
    let mut reserved = b.stock;
    for (slot, n) in reserved.iter_mut().zip(sent) {
        *slot = slot.checked_sub(n).ok_or("storehouse_shortage")?;
    }
    Ok((index, reserved))
}

impl Exchange {
    fn exchange(&self, camp: &Camp) -> Result<(usize, Stock)> {
        let (index, mut stock) = departure(camp, self.storehouse, self.sent)?;
        for (slot, n) in stock.iter_mut().zip(self.returned) {
            *slot = slot.checked_add(n).ok_or("storehouse_full")?;
        }
        if weight(stock) > u16::from(STORAGE) {
            return Err("storehouse_full");
        }
        Ok((index, stock))
    }

    pub(super) fn apply(&self, camp: &mut Camp) -> Result<()> {
        let (index, stock) = self.exchange(camp)?;
        for i in 0..3 {
            camp.spent[i] += u64::from(self.sent[i]);
            camp.created[i] += u64::from(self.returned[i]);
        }
        camp.buildings[index].stock = stock;
        Ok(())
    }
}

/// An opaque, checked store change. No public constructor accepts item totals.
pub struct Delivery {
    tip: Hash,
    at: u64,
    change: Pending,
    report: Value,
}

impl Delivery {
    pub fn report(&self) -> &Value {
        &self.report
    }
    /// Check construction against the verified arrival, without granting a way
    /// to publish it before the voyage has actually delivered the cargo.
    pub fn preview_extension(&self, spec: &Extension) -> std::result::Result<Value, Blocked> {
        let preview = super::construction::Preview::build(
            &self.change.next,
            self.at + 1,
            self.change.tip,
            spec,
        )?;
        Ok(preview.report)
    }
}

impl Store {
    pub fn provision(&self, tip: &str, storehouse: Id, book: Book) -> Result<Book> {
        self.check().map_err(|_| "reopen_settlement")?;
        if tip != self.tip() {
            return Err("settlement_changed");
        }
        departure(self.camp(), storehouse, materials(book.definition().depot))?;
        book.provision(Outpost {
            tip: tip.to_owned(),
            storehouse,
        })
    }

    pub fn delivery(&self, book: &Book, progress: &[u8]) -> Result<Delivery> {
        self.check().map_err(|_| "reopen_settlement")?;
        let home = book
            .definition()
            .outpost
            .as_ref()
            .ok_or("unprovisioned_campaign")?;
        if home.tip != self.tip() {
            return Err("settlement_changed");
        }
        let progress = Progress::read(book, progress)?;
        let (depot, head) = progress.cargo()?;
        let mut returned = [0; 3];
        for (slot, count) in returned.iter_mut().zip(depot) {
            *slot = u8::try_from(count).map_err(|_| "storehouse_full")?;
        }
        let bill = Exchange {
            storehouse: home.storehouse,
            sent: materials(book.definition().depot),
            returned,
            journey: codec::hash(&head).map_err(|_| "receipt_encoding")?,
        };
        let (index, _) = bill.exchange(self.camp())?;
        let change = self
            .prepare(Event::Freight(bill))
            .map_err(|_| "settlement_limit")?;
        change
            .next
            .validate(self.at + 1)
            .map_err(|_| "settlement_limit")?;
        let report = json!({
            "version":1,"campaign":book.id(),"head":head,"storehouse":home.storehouse,
            "tip":home.tip,"next_tip":codec::hex(change.tip),"tick":self.camp().tick(),
            "items":["timber","stone","fruit","board","axe"],
            "before":self.camp().buildings[index].stock,"sent":[bill.sent[0],bill.sent[1],bill.sent[2],0,0],
            "returned":[returned[0],returned[1],returned[2],0,0],
            "after":change.next.camp.buildings[index].stock,
        });
        Ok(Delivery {
            tip: self.tip,
            at: self.at,
            change,
            report,
        })
    }

    pub fn deliver(&mut self, receipt: Delivery) -> io::Result<Reply> {
        self.check()?;
        if receipt.tip != self.tip || receipt.at != self.at {
            return Err(invalid("Stale delivery"));
        }
        self.commit(receipt.change)
    }
}
