use super::*;
use crate::hunt::{Check, MAX_BYTES, MAX_TICKS};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::Path,
};
const MAGIC: &[u8; 8] = b"TVHUNT01";

pub struct Timeline {
    hunt: Hunt,
    transcript: Transcript,
    script: Vec<u8>,
    pub(super) id: [u8; 32],
    rows: Vec<u8>,
    prefixes: Vec<[u8; 32]>,
    events: Events,
}
impl Timeline {
    pub fn new(script: Script) -> io::Result<Self> {
        let hunt = Hunt::new(script).map_err(reject)?;
        let script = serde_json::to_vec(hunt.script())?;
        if script.len() > MAX_BYTES {
            return Err(invalid("Script too large"));
        }
        let id = Sha256::digest(&script).into();
        let transcript = Transcript::new(&hunt);
        let prefixes = vec![transcript.fingerprint()];
        Ok(Self {
            hunt,
            transcript,
            script,
            id,
            rows: vec![],
            prefixes,
            events: Events::default(),
        })
    }
    pub fn hunt(&self) -> &Hunt {
        &self.hunt
    }
    pub fn last(&self) -> &Events {
        &self.events
    }
    pub fn boundary(&self) -> u32 {
        self.hunt.state().tick
    }
    pub fn complete(&self) -> bool {
        self.boundary() == self.hunt.script().ticks
    }
    pub fn summary(&self) -> &Summary {
        self.transcript.summary()
    }
    pub fn digest(&self) -> String {
        self.transcript.digest()
    }
    pub fn fingerprint(&self) -> [u8; 32] {
        *self.prefixes.last().unwrap()
    }
    pub(super) fn suffix(&self, start: u32, fingerprint: &[u8]) -> Option<&[u8]> {
        if self.prefixes.get(start as usize)?.as_slice() != fingerprint {
            return None;
        }
        self.rows.get(start as usize * 4..)
    }
    pub fn orders(&self, tick: u32) -> io::Result<Orders> {
        if tick >= self.boundary() {
            return Err(invalid("Tick outside recording"));
        }
        let offset = tick as usize * 4;
        decode_turn(self.rows[offset..offset + 4].try_into().unwrap())
    }
    pub fn commit(&mut self, orders: Orders) -> io::Result<[u8; 4]> {
        let record = encode_turn(orders)?;
        let events = self.hunt.step(orders).map_err(reject)?;
        self.append(orders, record, events);
        Ok(record)
    }
    /// Commit the same turn and expose the contact checks before damage removes a swing.
    pub fn commit_inspected(&mut self, orders: Orders) -> io::Result<Vec<Check>> {
        let record = encode_turn(orders)?;
        let (events, checks) = self.hunt.inspect(orders).map_err(reject)?;
        self.append(orders, record, events);
        Ok(checks)
    }
    fn append(&mut self, orders: Orders, record: [u8; 4], events: Events) {
        self.transcript.add(orders, self.hunt.state(), &events);
        self.rows.extend_from_slice(&record);
        self.prefixes.push(self.transcript.fingerprint());
        self.events = events;
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut out = BufWriter::new(File::create_new(path)?);
        self.write(&mut out)?;
        out.flush()?;
        out.get_ref().sync_all()
    }
    /// Encode the portable recording. The caller owns flushing and publication.
    pub fn write(&self, mut out: impl Write) -> io::Result<()> {
        out.write_all(MAGIC)?;
        out.write_all(&(self.script.len() as u32).to_le_bytes())?;
        out.write_all(&self.script)?;
        out.write_all(&self.boundary().to_le_bytes())?;
        out.write_all(&self.rows)?;
        out.write_all(&self.fingerprint())
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::read(BufReader::new(File::open(path)?))
    }
    fn read(mut input: impl Read) -> io::Result<Self> {
        if &take::<8>(&mut input)? != MAGIC {
            return Err(invalid("Unknown recording version"));
        }
        let len = u32::from_le_bytes(take(&mut input)?) as usize;
        if len > MAX_BYTES {
            return Err(invalid("Script too large"));
        }
        let mut bytes = vec![0; len];
        input.read_exact(&mut bytes)?;
        let mut timeline = Self::new(Script::read(&bytes).map_err(reject)?)?;
        if timeline.script != bytes {
            return Err(invalid("Noncanonical recording header"));
        }
        let count = u32::from_le_bytes(take(&mut input)?);
        if count > MAX_TICKS || count > timeline.hunt.script().ticks {
            return Err(invalid("Invalid turn count"));
        }
        for _ in 0..count {
            timeline.commit(decode_turn(take(&mut input)?)?)?;
        }
        if timeline.fingerprint() != take::<32>(&mut input)? || input.read(&mut [0])? != 0 {
            return Err(invalid("Recording mismatch"));
        }
        Ok(timeline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inspecting_contacts_preserves_every_turn_and_the_complete_record() {
        use crate::hunt::{Decision, SAMPLE};
        let spec = Script::read(SAMPLE.as_bytes()).unwrap();
        let mut reference = Timeline::new(spec.clone()).unwrap();
        let mut instrumented = Timeline::new(spec).unwrap();
        let mut hits = 0;
        let mut repeated = 0;
        while !reference.complete() {
            let orders = reference.hunt().scripted();
            reference.commit(orders).unwrap();
            let checks = instrumented.commit_inspected(orders).unwrap();
            let accepted = checks
                .iter()
                .filter(|c| c.result == Decision::Hit)
                .map(|c| c.candidate)
                .collect::<Vec<_>>();
            hits += accepted.len();
            repeated += checks
                .iter()
                .filter(|c| c.result == Decision::AlreadyHit)
                .count();
            assert_eq!(accepted, reference.last().strikes);
            assert_eq!(reference.last(), instrumented.last());
            assert_eq!(reference.fingerprint(), instrumented.fingerprint());
        }
        assert!(hits > 0 && repeated > 0);
        assert!(
            instrumented
                .commit_inspected(reference.orders(0).unwrap())
                .is_err()
        );
        let mut a = Vec::new();
        let mut b = Vec::new();
        reference.write(&mut a).unwrap();
        instrumented.write(&mut b).unwrap();
        assert_eq!(a, b);
    }
    #[test]
    fn interrupted_and_changed_recordings_are_rejected() {
        let mut t = Timeline::new(Script::read(crate::hunt::SAMPLE.as_bytes()).unwrap()).unwrap();
        let from = t.fingerprint();
        let orders = t.hunt().scripted();
        let record = t.commit(orders).unwrap();
        t.commit(t.hunt().scripted()).unwrap();
        assert!(t.suffix(0, &t.fingerprint()).is_none());
        assert!(t.suffix(u32::MAX, &from).is_none());
        assert_eq!(&t.suffix(0, &from).unwrap()[..4], &record);
        assert_eq!(t.suffix(2, &t.fingerprint()).unwrap().len(), 0);
        let mut bytes = vec![];
        t.write(&mut bytes).unwrap();
        let restored = Timeline::read(bytes.as_slice()).unwrap();
        assert_eq!(restored.orders(0).unwrap(), orders);
        assert_eq!(restored.hunt().state(), t.hunt().state());
        assert_eq!(restored.digest(), t.digest());
        assert!(restored.orders(2).is_err());
        let n = bytes.len();
        for end in [0, 7, 11, 12, 120, n - 41, n - 40, n - 32, n - 1] {
            assert!(Timeline::read(&bytes[..end]).is_err());
        }
        for i in [0, 8, 12, n - 41, n - 40, n - 1] {
            bytes[i] ^= 1;
            assert!(Timeline::read(bytes.as_slice()).is_err());
            bytes[i] ^= 1;
        }
        bytes.push(0);
        assert!(Timeline::read(bytes.as_slice()).is_err());
    }
}
