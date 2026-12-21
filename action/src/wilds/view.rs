use super::{Body, Coord, MAX_REPLY, Plan, Result, World};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub tick: u32,
    pub digest: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub world: Plan,
    pub region: Coord,
    pub tick: u32,
    pub since: Option<Revision>,
    pub max_bytes: usize,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Snapshot {
    pub region: Coord,
    pub actors: Vec<Body>,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Versioned {
    pub revision: Revision,
    pub snapshot: Snapshot,
}
pub(super) fn hash_body(h: &mut Sha256, a: &Body) {
    h.update(a.id.to_le_bytes());
    h.update([
        a.kind as u8,
        a.motion as u8,
        a.heading[0] as u8,
        a.heading[1] as u8,
    ]);
    for v in a.local {
        h.update(v.to_le_bytes());
    }
}
impl World {
    pub fn snapshot(&self, key: Coord) -> Result<Snapshot> {
        if !super::within(key, self.radius) {
            return Err("outside_world");
        }
        let herd = self.active.get(&key).ok_or("inactive_region")?;
        let mut actors =
            Vec::with_capacity(herd.animals.len() + herd.residents.count_ones() as usize);
        actors.extend(self.residents(key).unwrap());
        actors.extend_from_slice(&herd.animals);
        Ok(Snapshot {
            region: key,
            actors,
        })
    }
    pub fn versioned(&self, key: Coord) -> Result<Versioned> {
        let snapshot = self.snapshot(key)?;
        let mut h = Sha256::new();
        h.update(b"ridgewater-view-1");
        h.update(self.seed.to_le_bytes());
        h.update(self.radius.to_le_bytes());
        h.update([self.density]);
        h.update(self.tick.to_le_bytes());
        for v in key {
            h.update(v.to_le_bytes());
        }
        for a in &snapshot.actors {
            hash_body(&mut h, a);
        }
        let revision = Revision {
            tick: self.tick,
            digest: format!("{:x}", h.finalize()),
        };
        Ok(Versioned { revision, snapshot })
    }
}
fn find(rows: &[Body], id: u64) -> Option<&Body> {
    rows.binary_search_by_key(&id, |v| v.id)
        .ok()
        .map(|i| &rows[i])
}

impl Query {
    pub fn replay(self) -> Result<Value> {
        if !(512..=MAX_REPLY).contains(&self.max_bytes) {
            return Err("invalid_reply_limit");
        }
        self.world.budget(self.tick)?;
        if !super::within(self.region, self.world.radius) {
            return Err("outside_world");
        }
        let mut w = World::new(self.world)?;
        let mut pages = 1;
        let old = if let Some(ref requested) = self.since {
            if requested.tick > self.tick
                || requested.digest.len() != 64
                || !requested
                    .digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err("invalid_revision");
            }
            w.advance_to(requested.tick)?;
            let earlier = w.versioned(self.region)?;
            if earlier.revision != *requested {
                return Err("revision_conflict");
            }
            pages += 1;
            earlier.snapshot.actors
        } else {
            Vec::new()
        };
        w.advance_to(self.tick)?;
        let current = w.versioned(self.region)?;
        let now = &current.snapshot.actors;
        let upsert: Vec<_> = now
            .iter()
            .filter(|a| find(&old, a.id) != Some(*a))
            .collect();
        let removed: Vec<_> = old
            .iter()
            .filter(|a| find(now, a.id).is_none())
            .map(|a| a.id)
            .collect();
        let mut data = json!({"api":1,"status":"ok","version":1,"region":self.region,"since":self.since,
            "revision":current.revision,"upsert":upsert,"removed":removed,
            "metrics":{"pages":pages,"copied_bodies":now.len()+old.len(),
            "body_bytes":(now.len()+old.len())*size_of::<Body>(),"returned_bytes":0}});
        // The length includes its own decimal representation and the CLI envelope.
        loop {
            let len = serde_json::to_vec(&data).unwrap().len();
            if len > self.max_bytes {
                return Err("reply_limit");
            }
            if data["metrics"]["returned_bytes"] == len {
                return Ok(data);
            }
            data["metrics"]["returned_bytes"] = json!(len);
        }
    }
}
