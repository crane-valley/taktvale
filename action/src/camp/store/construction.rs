//! Preview a branch with all the ordinary inputs and receipt deliveries.
//! The destination only needs a checkpoint. The original history stays put.
use super::*;
use brief::{Addition, Blocked, Extension};
use serde_json::{Value, json};

/// Keep the source writer locked between validation and publication.
pub struct Construction<'a> {
    base: &'a Store,
    at: u64,
    tip: Hash,
    image: Image,
    report: Value,
}

impl Construction<'_> {
    pub fn report(&self) -> &Value {
        &self.report
    }

    pub fn publish(self, expected: &str, root: &Path) -> io::Result<Store> {
        if self.report["preview_id"].as_str() != Some(expected) {
            return Err(invalid("Stale extension preview"));
        }
        self.base.files.outside(root)?;
        Store::init(root, self.at, self.tip, self.image)
    }
}

impl Store {
    pub fn preview_extension(&self, spec: Extension) -> Result<Construction<'_>, Blocked> {
        self.check().map_err(|_| Blocked::NeedsReopen)?;
        let file = spec.digest;
        let Addition {
            inputs,
            spans,
            names,
            result,
        } = spec.expand(self.camp())?;
        let mut image = self.image.clone();
        let mut at = self.at;
        let mut tip = self.tip;
        for &input in &inputs {
            for event in [
                image.delivery(input).map(Event::Deliver),
                Some(Event::Input(input)),
            ]
            .into_iter()
            .flatten()
            {
                let pending =
                    prepare_event(&image, at, tip, event).map_err(|_| Blocked::StorageLimit)?;
                image = pending.next;
                tip = pending.tip;
                at += 1;
            }
        }
        if image.camp != result || !result.ledger().balanced {
            return Err(Blocked::ReplayMismatch);
        }
        image.validate(at).map_err(|_| Blocked::StorageLimit)?;
        let hash = codec::hash(&image).map_err(|_| Blocked::StorageLimit)?;
        let id = codec::hash(&("settlement extension 1", self.tip, file, tip, hash))
            .map_err(|_| Blocked::StorageLimit)?;
        let report = json!({
            "version":1,"preview_id":codec::hex(id),"tip":self.tip(),"next_tip":codec::hex(tip),
            "cursor":self.cursor(),"next_cursor":image.cursor,"ordinal":self.at,"next_ordinal":at,
            "inputs":inputs,"spans":spans,"names":names,"items":ITEMS,
            "before":{"state":self.camp().digest(),"tick":self.camp().tick(),"buildings":self.camp().buildings(),"players":self.camp().players()},
            "after":{"state":result.digest(),"buildings":result.buildings(),"players":result.players(),"tick":result.tick(),
                "ledger":result.ledger()}
        });
        Ok(Construction {
            base: self,
            at,
            tip,
            image,
            report,
        })
    }
}
