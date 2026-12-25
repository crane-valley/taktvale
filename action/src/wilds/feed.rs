//! Bounded observer snapshots. Each delta indexes one immutable, sorted baseline.
use super::{Body, Coord, Kind, MAX_HERD, MAX_PATHS, Motion, RADIUS, Result, SIDE, World};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 4] = b"RWA1";
const FULL: u32 = u32::MAX;
const NEW: u16 = u16::MAX;
const GONE: u16 = 1 << 15;
const HEADER: usize = 79;
const ROW: usize = 17;
pub const MAX_ROWS: usize = MAX_HERD * 9 + MAX_PATHS;
pub const MAX_PACKET: usize = HEADER + ROW * MAX_ROWS;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Actor {
    pub at: Coord,
    pub body: Body,
}
impl Actor {
    fn create(key: Coord, body: Body) -> Self {
        Self {
            at: [key[0] * SIDE + body.local[0], key[1] * SIDE + body.local[1]],
            body,
        }
    }
    fn packed(self) -> u8 {
        let [x, z] = self.body.heading;
        let heading = ((x + 1) * 3 + z + 1) as u8;
        self.body.kind as u8 | ((self.body.motion as u8) << 2) | (heading << 4)
    }
    fn unpack(id: u64, at: Coord, flags: u8) -> Result<Self> {
        let heading = (flags >> 4) as i8;
        if heading > 8 || heading == 4 || !super::within(super::region(at), RADIUS) {
            return Err("invalid_pose");
        }
        let kind = match flags & 3 {
            0 => Kind::Traveller,
            1 => Kind::Hart,
            2 => Kind::Hare,
            _ => Kind::Boar,
        };
        let motion = match (flags >> 2) & 3 {
            0 => Motion::Rest,
            1 => Motion::Walk,
            2 if kind != Kind::Traveller => Motion::Flee,
            _ => return Err("invalid_pose"),
        };
        if kind == Kind::Traveller {
            if !(1..=MAX_PATHS as u64).contains(&id) {
                return Err("invalid_id");
            }
        } else {
            let [x, z] = super::region(at);
            let number = (x + RADIUS) as u64 * (2 * RADIUS + 1) as u64 + (z + RADIUS) as u64;
            if id < 1024 || (id - 1024) / MAX_HERD as u64 != number {
                return Err("invalid_id");
            }
        }
        Ok(Self {
            at,
            body: Body {
                id,
                kind,
                local: super::local(at),
                motion,
                heading: [heading / 3 - 1, heading % 3 - 1],
            },
        })
    }
    fn bytes(self) -> [u8; ROW] {
        let mut bytes = [0; ROW];
        bytes[..8].copy_from_slice(&self.body.id.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.at[0].to_le_bytes());
        bytes[12..16].copy_from_slice(&self.at[1].to_le_bytes());
        bytes[16] = self.packed();
        bytes
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    id: [u8; 32],
    slot: u8,
    tick: u32,
    actors: Vec<Actor>,
}

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub full: bool,
    pub checksum: [u8; 32],
}

impl View {
    pub fn sample(w: &World, slot: u8) -> Result<Self> {
        let mut actors = Vec::with_capacity(9 * w.density as usize + w.players.len());
        for key in w.interest(slot)? {
            actors.extend(
                w.residents(key)
                    .ok_or("inactive_region")?
                    .map(|b| Actor::create(key, b)),
            );
            actors.extend(
                w.animals(key)
                    .ok_or("inactive_region")?
                    .iter()
                    .map(|&b| Actor::create(key, b)),
            );
        }
        actors.sort_unstable_by_key(|a| a.body.id);
        Ok(Self {
            id: w.id,
            slot,
            tick: w.tick,
            actors,
        })
    }
    pub fn into_actors(self) -> Vec<Actor> {
        self.actors
    }
    pub fn actors(&self) -> &[Actor] {
        &self.actors
    }
    pub fn tick(&self) -> u32 {
        self.tick
    }
    pub fn full_len(&self) -> usize {
        HEADER + ROW * self.actors.len()
    }
    fn checksum(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(self.id);
        hash.update([self.slot]);
        hash.update(self.tick.to_le_bytes());
        for row in &self.actors {
            hash.update(row.bytes());
        }
        hash.finalize().into()
    }
    fn delta(&self, base: &Self, out: &mut Vec<u8>) -> bool {
        let (mut i, mut j) = (0, 0);
        while i < base.actors.len() || j < self.actors.len() {
            let old = base.actors.get(i);
            let new = self.actors.get(j);
            match (old, new) {
                (Some(a), Some(b)) if a.body.id == b.body.id => {
                    if a != b {
                        out.extend_from_slice(&(i as u16).to_le_bytes());
                        for k in 0..2 {
                            let Ok(delta) = i16::try_from(i64::from(b.at[k]) - i64::from(a.at[k]))
                            else {
                                return false;
                            };
                            out.extend_from_slice(&delta.to_le_bytes());
                        }
                        out.push(b.packed());
                    }
                    i += 1;
                    j += 1;
                }
                (Some(a), b) if b.is_none_or(|b| a.body.id < b.body.id) => {
                    out.extend_from_slice(&(GONE | i as u16).to_le_bytes());
                    i += 1;
                }
                (_, Some(b)) => {
                    out.extend_from_slice(&NEW.to_le_bytes());
                    out.extend_from_slice(&b.bytes());
                    j += 1;
                }
                _ => unreachable!(),
            }
            if out.len() >= self.full_len() {
                return false;
            }
        }
        true
    }
    pub fn encode(&self, base: Option<&Self>, out: &mut Vec<u8>) -> Result<bool> {
        Ok(self.frame(base, out)?.full)
    }
    pub(super) fn frame(&self, base: Option<&Self>, out: &mut Vec<u8>) -> Result<Frame> {
        if base.is_some_and(|b| b.id != self.id || b.slot != self.slot || b.tick >= self.tick) {
            return Err("invalid_baseline");
        }
        out.clear();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.id);
        out.push(self.slot);
        out.extend_from_slice(&self.tick.to_le_bytes());
        let index = out.len();
        out.extend_from_slice(&FULL.to_le_bytes());
        out.extend_from_slice(&(self.actors.len() as u16).to_le_bytes());
        let checksum = self.checksum();
        out.extend_from_slice(&checksum);
        debug_assert_eq!(out.len(), HEADER);
        if let Some(base) = base
            && self.delta(base, out)
        {
            out[index..index + 4].copy_from_slice(&base.tick.to_le_bytes());
            return Ok(Frame {
                full: false,
                checksum,
            });
        }
        out.truncate(HEADER);
        for a in &self.actors {
            out.extend_from_slice(&a.bytes());
        }
        Ok(Frame {
            full: true,
            checksum,
        })
    }
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let Some((bytes, rest)) = self.0.split_first_chunk::<N>() else {
            return Err("short_packet");
        };
        self.0 = rest;
        Ok(*bytes)
    }
    fn full(&mut self) -> Result<Actor> {
        let id = u64::from_le_bytes(self.take()?);
        let x = i32::from_le_bytes(self.take()?);
        let z = i32::from_le_bytes(self.take()?);
        Actor::unpack(id, [x, z], self.take::<1>()?[0])
    }
    fn delta(&mut self, base: &View, count: usize) -> Result<Vec<Actor>> {
        let mut rows = Vec::with_capacity(count);
        let mut cursor = 0;
        while !self.0.is_empty() {
            let code = u16::from_le_bytes(self.take()?);
            if code == NEW {
                rows.push(self.full()?);
            } else {
                let i = (code & !GONE) as usize;
                if i < cursor || i >= base.actors.len() {
                    return Err("invalid_index");
                }
                rows.extend_from_slice(&base.actors[cursor..i]);
                if code & GONE == 0 {
                    let old = base.actors[i];
                    let mut at = old.at;
                    for v in &mut at {
                        *v += i32::from(i16::from_le_bytes(self.take()?));
                    }
                    rows.push(Actor::unpack(old.body.id, at, self.take::<1>()?[0])?);
                }
                cursor = i + 1;
            }
            if rows.len() > count {
                return Err("invalid_count");
            }
        }
        rows.extend_from_slice(&base.actors[cursor..]);
        rows.sort_unstable_by_key(|a| a.body.id);
        Ok(rows)
    }
}
pub struct Replica {
    id: [u8; 32],
    slot: u8,
    last: Option<View>,
    radius: i32,
    density: u8,
    seats: usize,
    limit: u32,
}
impl Replica {
    /// Join a remote view without allocating or simulating any active herd.
    pub fn from_plan(mut plan: super::Plan, slot: u8) -> Result<Self> {
        let id = plan.prepare()?.finalize().into();
        if usize::from(slot) >= plan.paths.len() {
            return Err("unknown_slot");
        }
        Ok(Self {
            id,
            slot,
            last: None,
            radius: plan.radius,
            density: plan.herd,
            seats: plan.paths.len(),
            limit: plan.ticks,
        })
    }
    #[cfg(taktvale_suite)]
    pub(super) fn source(&self) -> &[u8; 32] {
        &self.id
    }
    #[cfg(taktvale_suite)]
    pub(super) fn forget(&mut self) {
        self.last = None;
    }
    pub fn new(world: &World, slot: u8) -> Result<Self> {
        if world.position(slot).is_none() {
            return Err("unknown_slot");
        }
        Ok(Self {
            id: world.id,
            slot,
            last: None,
            radius: world.radius,
            density: world.density,
            seats: world.players.len(),
            limit: world.limit,
        })
    }
    pub fn view(&self) -> Option<&View> {
        self.last.as_ref()
    }
    pub fn receive(&mut self, packet: &[u8]) -> Result<()> {
        self.apply(packet).map(|_| ())
    }
    pub(super) fn apply(&mut self, packet: &[u8]) -> Result<Frame> {
        if packet.len() > MAX_PACKET {
            return Err("packet_limit");
        }
        let mut r = Reader(packet);
        if &r.take::<4>()? != MAGIC || r.take::<32>()? != self.id || r.take::<1>()?[0] != self.slot
        {
            return Err("wrong_stream");
        }
        let tick = u32::from_le_bytes(r.take()?);
        if tick > self.limit || self.last.as_ref().is_some_and(|v| tick <= v.tick) {
            return Err("stale_snapshot");
        }
        let base = u32::from_le_bytes(r.take()?);
        let count = u16::from_le_bytes(r.take()?) as usize;
        if !(1..=MAX_ROWS).contains(&count) {
            return Err("invalid_count");
        }
        let hash = r.take::<32>()?;
        let actors = if base == FULL {
            if r.0.len() != count * ROW {
                return Err("bad_snapshot_length");
            }
            (0..count).map(|_| r.full()).collect::<Result<Vec<_>>>()?
        } else {
            if packet.len() >= HEADER + count * ROW {
                return Err("inefficient_delta");
            }
            let old = self
                .last
                .as_ref()
                .filter(|v| v.tick == base)
                .ok_or("need_full")?;
            r.delta(old, count)?
        };
        if actors.len() != count || !actors.windows(2).all(|a| a[0].body.id < a[1].body.id) {
            return Err("invalid_roster");
        }
        let focus = actors
            .iter()
            .find(|a| a.body.id == 1 + u64::from(self.slot))
            .ok_or("missing_observer")?;
        let centre = super::region(focus.at);
        let mut population = 0usize;
        for a in &actors {
            let key = super::region(a.at);
            if !super::within(key, self.radius)
                || (0..2).any(|axis| key[axis].abs_diff(centre[axis]) > 1)
            {
                return Err("outside_interest");
            }
            if a.body.kind == Kind::Traveller {
                if a.body.id > self.seats as u64 {
                    return Err("unknown_slot");
                }
            } else {
                if (a.body.id - 1024) % MAX_HERD as u64 >= u64::from(self.density) {
                    return Err("invalid_id");
                }
                population += 1;
            }
        }
        if population != super::neighbours(centre, self.radius).count() * usize::from(self.density)
        {
            return Err("invalid_population");
        }
        let next = View {
            id: self.id,
            slot: self.slot,
            tick,
            actors,
        };
        if next.checksum() != hash {
            return Err("snapshot_corrupt");
        }
        self.last = Some(next);
        Ok(Frame {
            full: base == FULL,
            checksum: hash,
        })
    }
}
