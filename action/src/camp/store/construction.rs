//! Preview a branch with all the ordinary inputs and receipt deliveries.
//! The destination only needs a checkpoint. The original history stays put.
use super::*;
use brief::{Addition, Blocked, Extension};
use serde_json::{Value, json};

/// Keep the source writer locked between validation and publication.
pub struct Construction<'a> {
    base: &'a Store,
    preview: Preview,
}

pub(super) struct Preview {
    at: u64,
    tip: Hash,
    image: Image,
    pub(super) report: Value,
}

impl Construction<'_> {
    pub fn report(&self) -> &Value {
        &self.preview.report
    }

    pub fn publish(self, expected: &str, root: &Path) -> io::Result<Store> {
        let preview = self.preview;
        if preview.report["preview_id"].as_str() != Some(expected) {
            return Err(invalid("Stale extension preview"));
        }
        self.base.files.outside(root)?;
        Store::init(root, preview.at, preview.tip, preview.image)
    }
}

impl Store {
    pub fn preview_extension(&self, spec: Extension) -> Result<Construction<'_>, Blocked> {
        self.check().map_err(|_| Blocked::NeedsReopen)?;
        Ok(Construction {
            base: self,
            preview: Preview::build(&self.image, self.at, self.tip, &spec)?,
        })
    }
}

impl Preview {
    pub(super) fn build(
        base: &Image,
        ordinal: u64,
        first: Hash,
        spec: &Extension,
    ) -> Result<Self, Blocked> {
        let file = spec.digest;
        let Addition {
            inputs,
            spans,
            names,
            result,
        } = spec.expand(&base.camp)?;
        let mut image = base.clone();
        let mut at = ordinal;
        let mut tip = first;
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
        let id = codec::hash(&("settlement extension 1", first, file, tip, hash))
            .map_err(|_| Blocked::StorageLimit)?;
        let report = json!({
            "version":1,"preview_id":codec::hex(id),"tip":codec::hex(first),"next_tip":codec::hex(tip),
            "cursor":base.cursor,"next_cursor":image.cursor,"ordinal":ordinal,"next_ordinal":at,
            "inputs":inputs,"spans":spans,"names":names,"items":ITEMS,
            "before":{"state":base.camp.digest(),"tick":base.camp.tick(),"buildings":base.camp.buildings(),"players":base.camp.players()},
            "after":{"state":result.digest(),"buildings":result.buildings(),"players":result.players(),"tick":result.tick(),
                "ledger":result.ledger()}
        });
        Ok(Preview {
            at,
            tip,
            image,
            report,
        })
    }
}
