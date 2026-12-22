//! Publish simulation state, ownership and retry identity at a single commit point.
pub(crate) mod regions;
use super::*;
use crate::publication::Files;
use regions::Regions;

const SLOT: &str = "owners.json";
const MAX_RECORD: u64 = 64 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Parent {
    boundary: u32,
    tip: String,
}

impl Session<'_, '_> {
    fn record(&self, previous: &Option<Parent>) -> io::Result<Vec<u8>> {
        let bytes = serde_json::to_vec(
            &json!({"version":FORMAT,"previous":previous,"state":self.snapshot()?}),
        )?;
        if bytes.len() as u64 > MAX_RECORD {
            return Err(invalid("Oversized ownership checkpoint"));
        }
        Ok(bytes)
    }

    fn recover(
        &mut self,
        files: &Files,
        regions: Option<&mut Regions>,
    ) -> io::Result<Option<Parent>> {
        let bytes = match regions {
            Some(archive) => archive.read(files)?,
            None => files.read(SLOT, MAX_RECORD)?,
        };
        let data: Value = serde_json::from_slice(&bytes)?;
        if data["state"]["source"] != hex(&self.trial.identity) {
            return Err(invalid("Ownership source changed"));
        }
        let boundary = serde_json::from_value::<u32>(data["state"]["boundary"].clone())?;
        let previous: Option<Parent> = serde_json::from_value(data["previous"].clone())?;
        if let Some(prior) = &previous {
            if prior.boundary >= boundary {
                return Err(invalid("Invalid previous ownership boundary"));
            }
            self.advance(prior.boundary, false)?;
            if hex(&self.digest) != prior.tip {
                return Err(invalid("Invalid previous ownership tip"));
            }
        }
        self.advance(boundary, false)?;
        if self.record(&previous)? != bytes {
            return Err(invalid("Ownership replay diverged"));
        }
        Ok(previous)
    }

    fn publish(
        &self,
        files: &Files,
        previous: Option<Parent>,
        regions: Option<&mut Regions>,
    ) -> io::Result<()> {
        let bytes = self.record(&previous)?;
        if let Some(archive) = regions {
            return archive.publish(files, &bytes, self.owners.members());
        }
        files.publish(SLOT, &bytes)?;
        if files.read(SLOT, MAX_RECORD)? != bytes {
            return Err(invalid("Published ownership record changed"));
        }
        Ok(())
    }

    fn generate(&mut self, host: Host, stop: u32, trace: bool) -> io::Result<Vec<Value>> {
        if stop > self.end() || stop < self.live.tick() {
            return Err(invalid("Invalid ownership range"));
        }
        if stop > self.live.tick() {
            self.live.connect(host)?;
        }
        self.advance(stop, trace)
    }

    pub(super) fn execute(
        &mut self,
        op: Operation<'_>,
        host: Host,
        mut regions: Option<Regions>,
    ) -> io::Result<Value> {
        let mut output = json!({"ok":true,"version":FORMAT});
        match op {
            Operation::Run => {
                self.generate(host, self.end(), false)?;
            }
            Operation::Trace { first, count } => {
                if !(1..=64).contains(&count) {
                    return Err(invalid("Choose one to 64 ownership turns"));
                }
                let stop = first
                    .checked_add(count)
                    .filter(|&n| n <= self.end())
                    .ok_or_else(|| invalid("Invalid ownership trace range"))?;
                self.advance(first, false)?;
                output["before"] = self.snapshot()?;
                output["turns"] = Value::Array(self.generate(host, stop, true)?);
            }
            Operation::Create { dir, stop } => {
                self.generate(host, stop, false)?;
                let files = Files::acquire(dir, true)?;
                self.publish(&files, None, regions.as_mut())?;
            }
            Operation::Advance { dir, tip, stop } => {
                let files = Files::acquire(dir, false)?;
                let prior = self.recover(&files, regions.as_mut())?;
                let boundary = self.live.tick();
                let retry = stop == boundary && prior.is_some_and(|p| p.tip == tip);
                if !retry {
                    if tip != hex(&self.digest) || stop <= boundary {
                        return Err(invalid("Stale ownership tip or stop"));
                    }
                    self.generate(host, stop, false)?;
                    self.publish(
                        &files,
                        Some(Parent {
                            boundary,
                            tip: tip.into(),
                        }),
                        regions.as_mut(),
                    )?;
                }
                output["replayed_commit"] = json!(retry);
            }
            Operation::Inspect(dir) | Operation::Resume(dir) => {
                let files = Files::acquire(dir, false)?;
                output["previous"] = json!(self.recover(&files, regions.as_mut())?);
                if matches!(op, Operation::Resume(_)) {
                    output["resumed_at"] = json!(self.live.tick());
                    self.generate(host, self.end(), false)?;
                }
            }
        }
        if let Some(archive) = regions {
            output["storage"] = archive.summary()?;
        }
        output["state"] = self.snapshot()?;
        if let Some(traffic) = self.live.traffic() {
            output["traffic"] = json!(traffic);
        }
        Ok(output)
    }
}
