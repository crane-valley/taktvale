use super::{Hash, Pending, Store, codec, image::Event};
use crate::{
    Camp, Id, Mode, Reply, STORAGE, Stock, Structure,
    brief::{Blocked, Extension},
    chunk, weight,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;
use taktvale_host::invalid;

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;

pub struct Shipment<'a> {
    pub storehouse: Id,
    pub sent: [u8; 3],
    pub returned: [u8; 3],
    pub journey: &'a str,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exchange {
    storehouse: Id,
    sent: [u8; 3],
    returned: [u8; 3],
    journey: Hash,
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
    pub fn confirm(&self, tip: &str) -> Result<()> {
        self.check().map_err(|_| "reopen_settlement")?;
        if tip != self.tip() {
            return Err("settlement_changed");
        }
        Ok(())
    }

    pub fn can_send(&self, tip: &str, storehouse: Id, sent: [u8; 3]) -> Result<()> {
        self.confirm(tip)?;
        departure(self.camp(), storehouse, sent).map(|_| ())
    }

    pub fn delivery(&self, tip: &str, load: Shipment<'_>) -> Result<Delivery> {
        self.confirm(tip)?;
        let bill = Exchange {
            storehouse: load.storehouse,
            sent: load.sent,
            returned: load.returned,
            journey: codec::hash(&load.journey).map_err(|_| "receipt_encoding")?,
        };
        let (index, _) = bill.exchange(self.camp())?;
        let change = self
            .prepare(Event::Freight(bill))
            .map_err(|_| "settlement_limit")?;
        change
            .next
            .validate(self.at + 1)
            .map_err(|_| "settlement_limit")?;
        let [sent, returned] = [bill.sent, bill.returned].map(|[a, b, c]| [a, b, c, 0, 0]);
        let report = json!({
            "version":1,"head":load.journey,"storehouse":load.storehouse,
            "tip":tip,"next_tip":codec::hex(change.tip),"tick":self.camp().tick(),
            "items":["timber","stone","fruit","board","axe"],
            "before":self.camp().buildings[index].stock,"sent":sent,"returned":returned,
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
