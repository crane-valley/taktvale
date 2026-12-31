use super::*;
use brief::{Addition, Blocked, Extension};
use serde_json::{Value, json};
use std::path::Path;
use taktvale_host::journal::hex;

pub struct Construction<'a> {
    base: &'a Store,
    preview: Preview,
}

pub(super) struct Preview {
    after: Store,
    pub(super) report: Value,
}

impl<'a> Construction<'a> {
    pub(super) fn new(base: &'a Store, spec: &Extension) -> Result<Self, Blocked> {
        base.ready().map_err(|_| Blocked::NeedsReopen)?;
        Ok(Self {
            base,
            preview: Preview::build(base, spec)?,
        })
    }

    pub fn report(&self) -> &Value {
        &self.preview.report
    }

    pub fn publish(self, expected: &str, root: &Path) -> io::Result<Store> {
        let preview = self.preview;
        if preview.report["preview_id"].as_str() != Some(expected) {
            return Err(invalid("Stale extension preview"));
        }
        if let Some(files) = self.base.files() {
            files.outside(root)?;
        }
        preview.after.create(root)
    }
}

impl Preview {
    pub(super) fn build(base: &Store, spec: &Extension) -> Result<Self, Blocked> {
        let Addition {
            inputs,
            spans,
            names,
            result,
        } = spec.expand(base.camp())?;
        let events: Vec<_> = inputs.iter().copied().map(Event::Input).collect();
        let after = base
            .copy()
            .and_then(|mut after| after.append(&events).map(|_| after))
            .map_err(|_| Blocked::StorageLimit)?;
        if after.camp() != &result || !result.ledger().balanced {
            return Err(Blocked::ReplayMismatch);
        }
        let id = Sha256::new()
            .chain_update(b"settlement extension 2")
            .chain_update(base.position().tip)
            .chain_update(spec.digest)
            .chain_update(after.stamp())
            .finalize()
            .into();
        let report = json!({
            "version":1,"preview_id":hex(&id),"tip":base.tip(),"next_tip":after.tip(),
            "cursor":base.cursor(),"next_cursor":after.cursor(),
            "inputs":inputs,"spans":spans,"names":names,"items":ITEMS,
            "before":{"state":base.camp().digest(),"tick":base.camp().tick(),"buildings":base.camp().buildings(),"players":base.camp().players()},
            "after":{"state":result.digest(),"buildings":result.buildings(),"players":result.players(),"tick":result.tick(),
                "ledger":result.ledger()}
        });
        Ok(Self { after, report })
    }
}
