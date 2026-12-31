use super::{Event, Store, Village, construction::Preview};
use crate::{
    Id, Reply,
    brief::{Blocked, Extension},
    exchange::{Exchange, departure},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io;
use taktvale_host::{invalid, journal::Position};

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;

pub struct Shipment<'a> {
    pub storehouse: Id,
    pub sent: [u8; 3],
    pub returned: [u8; 3],
    pub journey: &'a str,
}

pub struct Delivery {
    from: Position,
    event: Event,
    after: Store,
    report: Value,
}

impl Delivery {
    pub fn report(&self) -> &Value {
        &self.report
    }
    pub fn preview_extension(&self, spec: &Extension) -> std::result::Result<Value, Blocked> {
        Ok(Preview::build(&self.after, spec)?.report)
    }
}

pub trait Depot: Sized {
    fn can_send(&self, tip: &str, storehouse: Id, sent: [u8; 3]) -> Result<()>;
    fn delivery(&self, tip: &str, load: Shipment<'_>) -> Result<Delivery>;
    fn deliver(&mut self, receipt: Delivery) -> io::Result<Reply>;
}

impl Depot for Store {
    fn can_send(&self, tip: &str, storehouse: Id, sent: [u8; 3]) -> Result<()> {
        self.confirm(tip)?;
        departure(self.camp(), storehouse, sent).map(|_| ())
    }

    fn delivery(&self, tip: &str, load: Shipment<'_>) -> Result<Delivery> {
        self.confirm(tip)?;
        let bill = Exchange {
            storehouse: load.storehouse,
            sent: load.sent,
            returned: load.returned,
            journey: Sha256::digest(load.journey).into(),
        };
        let (index, _) = bill.settle(self.camp())?;
        let event = Event::Freight(bill);
        let after = self
            .copy()
            .and_then(|mut after| after.append(&[event]).map(|_| after))
            .map_err(|_| "settlement_limit")?;
        let [sent, returned] = [bill.sent, bill.returned].map(|[a, b, c]| [a, b, c, 0, 0]);
        let report = json!({
            "version":1,"head":load.journey,"storehouse":load.storehouse,
            "tip":tip,"next_tip":after.tip(),"tick":self.camp().tick(),
            "items":["timber","stone","fruit","board","axe"],
            "before":self.camp().buildings[index].stock,"sent":sent,"returned":returned,
            "after":after.camp().buildings[index].stock,
        });
        Ok(Delivery {
            from: self.position(),
            event,
            after,
            report,
        })
    }

    fn deliver(&mut self, receipt: Delivery) -> io::Result<Reply> {
        self.ready()?;
        if receipt.from != self.position() {
            return Err(invalid("Stale delivery"));
        }
        Ok(self.append(&[receipt.event])?.remove(0))
    }
}
