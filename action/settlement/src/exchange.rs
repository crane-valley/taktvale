use crate::{Camp, Id, Mode, STORAGE, Stock, Structure, chunk, weight};
use std::io;
use taktvale_host::{
    binary::{Reader, WriteResult, Writer},
    journal::Hash,
};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Exchange {
    pub(crate) storehouse: Id,
    pub(crate) sent: [u8; 3],
    pub(crate) returned: [u8; 3],
    pub(crate) journey: Hash,
}

pub(crate) fn departure(camp: &Camp, storehouse: Id, sent: [u8; 3]) -> Result<(usize, Stock)> {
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
    pub(crate) fn write(self, out: &mut Writer<'_>) -> WriteResult<()> {
        out.u32(self.storehouse)?;
        out.put(&self.sent)?;
        out.put(&self.returned)?;
        out.put(&self.journey)
    }

    pub(crate) fn read(bytes: &[u8]) -> io::Result<Self> {
        let mut fields = Reader::new(bytes);
        let exchange = Self {
            storehouse: fields.u32()?,
            sent: fields.array()?,
            returned: fields.array()?,
            journey: fields.array()?,
        };
        fields.finish()?;
        Ok(exchange)
    }

    pub(crate) fn settle(&self, camp: &Camp) -> Result<(usize, Stock)> {
        let (index, mut stock) = departure(camp, self.storehouse, self.sent)?;
        for (slot, n) in stock.iter_mut().zip(self.returned) {
            *slot = slot.checked_add(n).ok_or("storehouse_full")?;
        }
        if weight(stock) > u16::from(STORAGE) {
            return Err("storehouse_full");
        }
        Ok((index, stock))
    }

    pub(crate) fn apply(&self, camp: &mut Camp) -> Result<()> {
        let (index, stock) = self.settle(camp)?;
        for i in 0..3 {
            camp.spent[i] += u64::from(self.sent[i]);
            camp.created[i] += u64::from(self.returned[i]);
        }
        camp.buildings[index].stock = stock;
        Ok(())
    }
}
