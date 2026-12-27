//! Indexes refer to the immutable, sorted baseline, never the list being edited.
use super::*;
use binary::{Reader, WriteResult, Writer};
use sha2::{Digest, Sha256};

const META: usize = 34;
pub(super) const HEADER: usize = META + 8;
pub(super) const ROW: usize = 22;
const INSERT: u8 = 255;
const X: u8 = 1;
const Z: u8 = 2;
const VALUE: u8 = 4;
const TAG: u8 = 8;
const ALL: u8 = X | Z | VALUE | TAG;

fn fields(out: &mut Writer<'_>, row: &Actor, mask: u8) -> WriteResult<()> {
    for (i, flag) in [X, Z].into_iter().enumerate() {
        if mask & flag != 0 {
            out.put(&row.at[i].to_le_bytes())?;
        }
    }
    if mask & VALUE != 0 {
        out.u32(row.value)?;
    }
    if mask & TAG != 0 {
        out.byte(row.tag)?;
    }
    Ok(())
}

fn insert(out: &mut Writer<'_>, row: &Actor) -> WriteResult<()> {
    out.byte(row.kind as u8)?;
    out.u64(row.id)?;
    fields(out, row, ALL)
}

fn changes(a: &Actor, b: &Actor) -> u8 {
    (u8::from(a.at[0] != b.at[0]) * X)
        | (u8::from(a.at[1] != b.at[1]) * Z)
        | (u8::from(a.value != b.value) * VALUE)
        | (u8::from(a.tag != b.tag) * TAG)
}

fn find(rows: &[Actor], actor: &Actor) -> Result<usize, usize> {
    rows.binary_search_by_key(&actor.key(), Actor::key)
}

fn delta(out: &mut Writer<'_>, old: &[Actor], new: &[Actor]) -> WriteResult<u8> {
    let mut count = 0;
    for (i, before) in old.iter().enumerate() {
        if let Ok(j) = find(new, before) {
            let mask = changes(before, &new[j]);
            if mask == 0 {
                continue;
            }
            out.byte(i as u8)?;
            out.byte(mask)?;
            fields(out, &new[j], mask)?;
        } else {
            out.byte(i as u8)?;
            out.byte(0)?;
        }
        count += 1;
    }
    for row in new {
        if find(old, row).is_err() {
            out.byte(INSERT)?;
            insert(out, row)?;
            count += 1;
        }
    }
    Ok(count)
}

fn full(rows: &[Actor], buf: &mut [u8]) -> WriteResult<usize> {
    let mut out = Writer::new(buf);
    for actor in rows {
        insert(&mut out, actor)?;
    }
    Ok(out.len())
}

fn digest(meta: &[u8], image: &[u8]) -> [u8; 8] {
    let hash = Sha256::new()
        .chain_update(meta)
        .chain_update(image)
        .finalize();
    hash[..8].try_into().unwrap()
}

pub(super) fn encode(
    channel: Channel,
    sequence: u32,
    view: &View,
    base: Option<&Entry>,
) -> io::Result<(Vec<u8>, [u8; 8])> {
    let sub = channel.subscription;
    let mut image = [0; MAX_BYTES];
    let len = full(&view.actors, &mut image[..sub.budget - HEADER])?;
    let mut frame = [0; MAX_BYTES];
    // An oversized patch cannot fit in this slice. A full refresh is always
    // affordable because the selector reserves space for every complete row.
    let mut patch = Writer::new(&mut frame[HEADER..HEADER + len]);
    let (baseline, count, payload) = if let Some(base) = base
        && base.view.phase == view.phase
        && let Ok(n) = delta(&mut patch, &base.view.actors, &view.actors)
        && patch.len() < len
    {
        (base.sequence, n, patch.len())
    } else {
        frame[HEADER..HEADER + len].copy_from_slice(&image[..len]);
        (0, view.actors.len() as u8, len)
    };
    let meta = binary::fixed::<META>(|w| {
        w.put(b"TVO1")?;
        w.byte(sub.game as u8)?;
        w.byte(sub.seat)?;
        w.u16(sub.budget as u16)?;
        w.u64(channel.id)?;
        w.u32(sequence)?;
        w.u32(baseline)?;
        w.u64(view.at)?;
        w.byte(view.phase as u8)?;
        w.byte(count)
    })?;
    let check = digest(&meta, &image[..len]);
    frame[..META].copy_from_slice(&meta);
    frame[META..HEADER].copy_from_slice(&check);
    Ok((frame[..HEADER + payload].to_vec(), check))
}

pub(super) struct Header {
    pub sequence: u32,
    pub baseline: u32,
    pub changes: u8,
    at: u64,
    phase: Phase,
    check: [u8; 8],
}

pub(super) fn read_header(channel: Channel, packet: &[u8]) -> io::Result<Header> {
    let sub = channel.subscription;
    if !(HEADER..=sub.budget).contains(&packet.len()) {
        return Err(invalid("Invalid observation size"));
    }
    let mut r = Reader::new(&packet[..HEADER]);
    if &r.array::<4>()? != b"TVO1"
        || r.byte()? != sub.game as u8
        || r.byte()? != sub.seat
        || usize::from(r.u16()?) != sub.budget
        || r.u64()? != channel.id
    {
        return Err(invalid("Wrong observation subscription"));
    }
    use Phase::*;
    let h = Header {
        sequence: r.u32()?,
        baseline: r.u32()?,
        at: r.u64()?,
        phase: r.lookup(&[Explore, Encounter, Return, Won, Frozen, Settlement])?,
        changes: r.byte()?,
        check: r.array()?,
    };
    r.finish()?;
    if h.baseline >= h.sequence
        || (h.phase == Settlement) != (sub.game == Game::Alder)
        || usize::from(h.changes) > 2 * sub.capacity()
        || (h.baseline == 0 && (h.changes == 0 || usize::from(h.changes) > sub.capacity()))
    {
        return Err(invalid("Invalid observation header"));
    }
    Ok(h)
}

fn update(r: &mut Reader<'_>, row: &mut Actor, mask: u8) -> io::Result<()> {
    for (i, flag) in [X, Z].into_iter().enumerate() {
        if mask & flag != 0 {
            row.at[i] = i32::from_le_bytes(r.array()?);
        }
    }
    if mask & VALUE != 0 {
        row.value = r.u32()?;
    }
    if mask & TAG != 0 {
        row.tag = r.byte()?;
    }
    Ok(())
}

fn read_actor(r: &mut Reader<'_>) -> io::Result<Actor> {
    use Kind::*;
    let mut row = Actor {
        kind: r.lookup(&[Player, Boss, Site, Animal, Node, Building])?,
        id: r.u64()?,
        at: [0; 2],
        value: 0,
        tag: 0,
    };
    update(r, &mut row, ALL)?;
    Ok(row)
}

impl Header {
    pub fn reconstruct(
        &self,
        sub: Subscription,
        packet: &[u8],
        base: Option<&Entry>,
    ) -> io::Result<Entry> {
        let mut r = Reader::new(&packet[HEADER..]);
        let mut rows = Vec::with_capacity(sub.capacity());
        let mut additions = self.changes;
        if let Some(base) = base {
            if base.view.phase != self.phase || base.view.at > self.at {
                return Err(invalid("Observation baseline mismatch"));
            }
            let old = &base.view.actors;
            let mut cursor = 0;
            while additions > 0 {
                let i = r.byte()?;
                if i == INSERT {
                    break;
                }
                let i = usize::from(i);
                if i < cursor || i >= old.len() {
                    return Err(invalid("Invalid observation index"));
                }
                rows.extend_from_slice(&old[cursor..i]);
                let mask = r.byte()?;
                if mask != 0 {
                    let mut actor = old[i];
                    update(&mut r, &mut actor, mask)?;
                    if changes(&old[i], &actor) != mask {
                        return Err(invalid("Invalid observation change mask"));
                    }
                    rows.push(actor);
                }
                cursor = i + 1;
                additions -= 1;
            }
            rows.extend_from_slice(&old[cursor..]);
        }
        if rows.len() + usize::from(additions) > sub.capacity() {
            return Err(invalid("Too many observation rows"));
        }
        let mut last = None;
        for i in 0..additions {
            if base.is_some() && i != 0 && r.byte()? != INSERT {
                return Err(invalid("Expected an observation insertion"));
            }
            let row = read_actor(&mut r)?;
            if last.is_some_and(|key| key >= row.key())
                || base.is_some_and(|b| find(&b.view.actors, &row).is_ok())
            {
                return Err(invalid("Duplicate or unordered observation"));
            }
            last = Some(row.key());
            let pos = rows.partition_point(|a| a.key() < row.key());
            rows.insert(pos, row);
        }
        r.finish()?;
        let view = View {
            at: self.at,
            phase: self.phase,
            actors: rows,
        };
        view.validate(sub)?;
        let mut image = [0; MAX_BYTES];
        let len = full(&view.actors, &mut image)?;
        if digest(&packet[..META], &image[..len]) != self.check {
            return Err(invalid("Observation reconstruction mismatch"));
        }
        Ok(Entry {
            sequence: self.sequence,
            digest: self.check,
            view,
        })
    }
}
