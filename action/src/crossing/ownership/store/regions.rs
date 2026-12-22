//! Bounded copy-on-write storage. Only the index makes a set of pages visible.
use super::*;
use crate::publication::Reader;
use std::collections::{BTreeMap, BTreeSet};

mod watch;
pub use watch::watch;

const INDEX: &str = "resident-index.json";
const MAX_INDEX: u64 = 8192;
const MAX_PAGE: u64 = 4096;
const SLOTS: u8 = 12;

fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes).into())
}

fn scale(metres: u8) -> io::Result<i64> {
    if !metres.is_power_of_two() || metres > 64 {
        return Err(invalid("Expected a power of two in 1..=64 metres"));
    }
    Ok(i64::from(metres) * METRE)
}

fn cell(feet: Position, width: i64) -> Cell {
    let [x, _, z] = feet.world();
    [x.div_euclid(width), z.div_euclid(width)]
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Blob {
    slot: u8,
    bytes: u64,
    sha256: String,
}

impl Blob {
    fn write(files: &Files, slot: u8, data: &[u8]) -> io::Result<Self> {
        files.publish(&format!("chunk-{slot}.json"), data)?;
        Ok(Self {
            slot,
            bytes: data.len() as u64,
            sha256: digest(data),
        })
    }

    fn read(&self, files: &Reader) -> io::Result<Vec<u8>> {
        let bytes = files.read(&format!("chunk-{}.json", self.slot), self.bytes)?;
        if bytes.len() as u64 != self.bytes || digest(&bytes) != self.sha256 {
            return Err(invalid("Checkpoint chunk changed"));
        }
        Ok(bytes)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Page {
    cell: Cell,
    entities: Vec<u8>,
    blob: Blob,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    entity: u8,
    generation: u32,
    cell: Cell,
    origin: Anchor,
    feet: Anchor,
    bundle: Option<Bundle>,
}

impl Saved {
    fn checked(self) -> io::Result<Resident> {
        let position = |a: Anchor| {
            Position::from_parts(a.region, a.local)
                .map_err(|_| invalid("Invalid resident position"))
        };
        Ok(Resident {
            entity: self.entity,
            generation: self.generation,
            cell: self.cell,
            origin: position(self.origin)?,
            feet: position(self.feet)?,
            bundle: self.bundle,
        })
    }
}

impl Page {
    fn read(&self, files: &Reader, width: i64) -> io::Result<Vec<Resident>> {
        let bytes = self.blob.read(files)?;
        let saved: Vec<Saved> = serde_json::from_slice(&bytes)?;
        let rows = saved
            .into_iter()
            .map(Saved::checked)
            .collect::<io::Result<Vec<_>>>()?;
        if !rows
            .iter()
            .map(|r| r.entity)
            .eq(self.entities.iter().copied())
            || rows.iter().any(|r| cell(r.feet, width) != self.cell)
            || serde_json::to_vec(&rows)? != bytes
        {
            return Err(invalid("Resident page does not match its index"));
        }
        Ok(rows)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u16,
    storage_metres: u8,
    boundary: u32,
    tip: String,
    simulation: Blob,
    pages: Vec<Page>,
}

impl Index {
    fn validate(&self) -> io::Result<()> {
        let width = scale(self.storage_metres)?;
        if self.version != 1
            || self.simulation.slot >= 2
            || self.simulation.bytes > MAX_RECORD
            || !(1..=5).contains(&self.pages.len())
            || !self.pages.windows(2).all(|p| p[0].cell < p[1].cell)
        {
            return Err(invalid("Invalid resident index"));
        }
        let mut slots = BTreeSet::new();
        let mut entities = BTreeSet::new();
        let bound = space3::LIMIT / width;
        for page in &self.pages {
            let blob = &page.blob;
            if !(2..SLOTS).contains(&blob.slot)
                || blob.bytes > MAX_PAGE
                || !slots.insert(blob.slot)
                || page.cell.iter().any(|n| !(-bound..bound).contains(n))
                || page.entities.is_empty()
                || !page.entities.windows(2).all(|ids| ids[0] < ids[1])
                || page
                    .entities
                    .iter()
                    .any(|&id| !(1..=5).contains(&id) || !entities.insert(id))
            {
                return Err(invalid("Invalid resident partition"));
            }
        }
        if entities.len() != 5 {
            return Err(invalid("Incomplete resident partition"));
        }
        Ok(())
    }

    fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_INDEX {
            return Err(invalid("Resident index too large"));
        }
        Ok(bytes)
    }

    fn open(files: &Reader, expected: Option<&str>) -> io::Result<Self> {
        let bytes = files.read(INDEX, MAX_INDEX)?;
        if expected.is_some_and(|pin| pin != digest(&bytes)) {
            return Err(invalid("Stale resident index"));
        }
        let index: Self = serde_json::from_slice(&bytes)?;
        if index.encode()? != bytes {
            return Err(invalid("Noncanonical resident index"));
        }
        Ok(index)
    }

    fn join(&self, files: &Reader) -> io::Result<Vec<u8>> {
        let width = scale(self.storage_metres)?;
        let bytes = self.simulation.read(files)?;
        let mut doc: Value = serde_json::from_slice(&bytes)?;
        if doc["state"]["boundary"] != self.boundary
            || doc["state"]["tip"] != self.tip
            || serde_json::to_vec(&doc)? != bytes
        {
            return Err(invalid("Mismatched simulation chunk"));
        }
        let mut residents = Vec::with_capacity(5);
        for page in &self.pages {
            residents.extend(page.read(files, width)?);
        }
        residents.sort_by_key(|r| r.entity);
        let owners = doc
            .pointer_mut("/state/owners")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| invalid("Missing ownership record"))?;
        if owners
            .insert("residents".into(), json!(residents))
            .is_some()
        {
            return Err(invalid("Duplicate resident record"));
        }
        Ok(serde_json::to_vec(&doc)?)
    }
}

pub(crate) struct Regions {
    metres: u8,
    current: Option<Index>,
    written: usize,
    reused: usize,
}

impl Regions {
    pub(crate) fn new(metres: u8) -> io::Result<Self> {
        scale(metres)?;
        Ok(Self {
            metres,
            current: None,
            written: 0,
            reused: 0,
        })
    }

    pub(super) fn read(&mut self, files: &Files) -> io::Result<Vec<u8>> {
        let index = Index::open(files.reader(), None)?;
        if index.storage_metres != self.metres {
            return Err(invalid("Storage scale changed"));
        }
        let bytes = index.join(files.reader())?;
        self.current = Some(index);
        Ok(bytes)
    }

    pub(super) fn publish(
        &mut self,
        files: &Files,
        record: &[u8],
        members: &[Resident; 5],
    ) -> io::Result<()> {
        let width = scale(self.metres)?;
        let mut groups = BTreeMap::<Cell, Vec<Resident>>::new();
        for &r in members {
            groups.entry(cell(r.feet, width)).or_default().push(r);
        }
        let mut doc: Value = serde_json::from_slice(record)?;
        doc["state"]["owners"]
            .as_object_mut()
            .ok_or_else(|| invalid("Missing owners"))?
            .remove("residents");
        let boundary = serde_json::from_value(doc["state"]["boundary"].clone())?;
        let tip = serde_json::from_value(doc["state"]["tip"].clone())?;
        let old = self.current.as_ref();
        let slot = old.map_or(0, |i| 1 - i.simulation.slot);
        let simulation = Blob::write(files, slot, &serde_json::to_vec(&doc)?)?;

        // Every active slot stays reserved until the index switches, even for evicted cells.
        let active = old.map_or(&[][..], |i| i.pages.as_slice());
        let mut spare = (2..SLOTS).filter(|slot| active.iter().all(|p| p.blob.slot != *slot));
        let mut pages = vec![];
        for (key, rows) in groups {
            let bytes = serde_json::to_vec(&rows)?;
            let blob = if let Some(page) = active
                .iter()
                .find(|p| p.cell == key && p.blob.sha256 == digest(&bytes))
            {
                self.reused += 1;
                page.blob.clone()
            } else {
                self.written += 1;
                Blob::write(
                    files,
                    spare.next().ok_or_else(|| invalid("No resident slot"))?,
                    &bytes,
                )?
            };
            pages.push(Page {
                cell: key,
                entities: rows.iter().map(|r| r.entity).collect(),
                blob,
            });
        }
        let index = Index {
            version: 1,
            storage_metres: self.metres,
            boundary,
            tip,
            simulation,
            pages,
        };
        let encoded = index.encode()?;
        if index.join(files.reader())? != record {
            return Err(invalid("Stored partition changed the checkpoint"));
        }
        files.publish(INDEX, &encoded)?;
        if files.read(INDEX, MAX_INDEX)? != encoded {
            return Err(invalid("Published resident index changed"));
        }
        self.current = Some(index);
        Ok(())
    }

    pub(super) fn summary(&self) -> io::Result<Value> {
        let index = self
            .current
            .as_ref()
            .ok_or_else(|| invalid("Missing resident index"))?;
        let bytes = index.encode()?;
        Ok(
            json!({"version":1,"boundary":index.boundary,"tip":index.tip,
            "storage_metres":self.metres,"index_sha256":digest(&bytes),"index_bytes":bytes.len(),
            "simulation_bytes":index.simulation.bytes,"resident_pages":index.pages.len(),
            "resident_bytes":index.pages.iter().map(|p|p.blob.bytes).sum::<u64>(),
            "written_pages":self.written,"reused_pages":self.reused}),
        )
    }
}
