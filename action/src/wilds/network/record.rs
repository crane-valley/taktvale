//! Store only snapshots that the follower accepted. Wait for the final
//! publication notice before returning anything the caller can persist.
use super::{FULL_PERIOD, History, LIMIT, PERIOD, invalid, next, valid_tip};
#[cfg(taktvale_suite)]
use super::{Follow, client};
use crate::wilds::{
    MAX_INPUT, Plan, World,
    feed::{MAX_PACKET, Replica, View},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io;
#[cfg(test)]
mod tests;

const MAGIC: &[u8; 4] = b"RWV1";
const META: usize = MAX_INPUT + 512;
const MAX_VIEWS: usize = LIMIT.div_ceil(PERIOD) as usize + 1;
pub const MAX_BYTES: usize = 8 + META + (2 + MAX_PACKET) * MAX_VIEWS + 32;

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Publication {
    start_tip: String,
    stop_tip: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Header {
    plan: Plan,
    slot: u8,
    start: u32,
    stop: u32,
    publication: Option<Publication>,
    history_sha256: String,
}

fn append(stream: &mut Vec<u8>, frame: &[u8]) {
    stream.extend_from_slice(&(frame.len() as u16).to_le_bytes());
    stream.extend_from_slice(frame);
}

fn seal(header: Header, packets: &[u8]) -> io::Result<Vec<u8>> {
    let metadata = serde_json::to_vec(&header)?;
    if metadata.len() > META || metadata.len() + packets.len() + 40 > MAX_BYTES {
        return Err(invalid("View recording exceeds the limit"));
    }
    let mut file = Vec::with_capacity(40 + metadata.len() + packets.len());
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
    file.extend_from_slice(&metadata);
    file.extend_from_slice(packets);
    let digest = Sha256::digest(&file);
    file.extend_from_slice(&digest);
    Ok(file)
}

/// Follow a live stream. Include a repaired full view and omit the
/// discarded delta, so playback never needs the failed baseline.
#[cfg(taktvale_suite)]
pub fn follow(plan: Plan, config: Follow<'_>) -> io::Result<(Value, Vec<u8>)> {
    let slot = config.slot;
    let start_tip = config.tip.to_owned();
    let mut packets = Vec::new();
    let finished = client::receive(plan.clone(), config, |packet| append(&mut packets, packet))?;
    let header = Header {
        plan,
        slot,
        start: finished.start,
        stop: finished.stop,
        publication: Some(Publication {
            start_tip,
            stop_tip: finished.tip,
        }),
        history_sha256: finished.history,
    };
    Ok((finished.report, seal(header, &packets)?))
}

/// Generate a local reference without claiming a network exchange or save.
pub fn reference(plan: Plan, slot: u8, start: u32, stop: u32) -> io::Result<Vec<u8>> {
    if !(1..=LIMIT).contains(&stop.saturating_sub(start)) {
        return Err(invalid("Expected 1..3600 ticks"));
    }
    plan.budget(stop).map_err(invalid)?;
    let mut world = World::new(plan.clone()).map_err(invalid)?;
    let mut packets = Vec::new();
    let mut scratch = Vec::with_capacity(MAX_PACKET);
    let mut history = History::new();
    let mut last = None;
    let mut tick = start;
    loop {
        world.advance_to(tick).map_err(invalid)?;
        let view = View::sample(&world, slot).map_err(invalid)?;
        let base = if (tick - start).is_multiple_of(FULL_PERIOD) {
            None
        } else {
            last.as_ref()
        };
        let frame = view.frame(base, &mut scratch).map_err(invalid)?;
        append(&mut packets, &scratch);
        history.accept(&view, frame.checksum);
        if tick == stop {
            break;
        }
        last = Some(view);
        tick = next(tick, stop);
    }
    seal(
        Header {
            plan,
            slot,
            start,
            stop,
            publication: None,
            history_sha256: history.digest(),
        },
        &packets,
    )
}

fn take<'a>(bytes: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (part, rest) = bytes
        .split_at_checked(n)
        .ok_or_else(|| invalid("Incomplete view recording"))?;
    *bytes = rest;
    Ok(part)
}

/// A checked sequence of reconstructed interest sets. Reading the record
/// runs the follower decoder only. Use verify() for an independent replay.
pub struct Recording {
    header: Header,
    views: Vec<View>,
    full: u32,
}

impl Recording {
    pub fn read(bytes: &[u8]) -> io::Result<Self> {
        if !(40..=MAX_BYTES).contains(&bytes.len()) || &bytes[..4] != MAGIC {
            return Err(invalid("Expected a bounded RWV1 recording"));
        }
        let (data, hash) = bytes.split_at(bytes.len() - 32);
        if &Sha256::digest(data)[..] != hash {
            return Err(invalid("Damaged view recording"));
        }
        let size = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        if size > META {
            return Err(invalid("Recording metadata exceeds the limit"));
        }
        let mut stream = &data[8..];
        let metadata = take(&mut stream, size)?;
        let header: Header = serde_json::from_slice(metadata)?;
        if serde_json::to_vec(&header)? != metadata
            || !(1..=LIMIT).contains(&header.stop.saturating_sub(header.start))
            || header.publication.as_ref().is_some_and(|p| {
                !valid_tip(&p.start_tip) || !valid_tip(&p.stop_tip) || p.start_tip == p.stop_tip
            })
        {
            return Err(invalid("Invalid view recording metadata"));
        }
        header.plan.budget(header.stop).map_err(invalid)?;
        let mut replica = Replica::from_plan(header.plan.clone(), header.slot).map_err(invalid)?;
        let mut tick = header.start;
        let mut history = History::new();
        let mut views =
            Vec::with_capacity((header.stop - header.start).div_ceil(PERIOD) as usize + 1);
        let mut full = 0;
        loop {
            let len = u16::from_le_bytes(take(&mut stream, 2)?.try_into().unwrap());
            let packet = take(&mut stream, usize::from(len))?;
            let frame = replica.apply(packet).map_err(invalid)?;
            let view = replica.view().unwrap();
            if view.tick() != tick
                || (!frame.full && (tick - header.start).is_multiple_of(FULL_PERIOD))
            {
                return Err(invalid("Unexpected recording cadence"));
            }
            full += u32::from(frame.full);
            history.accept(view, frame.checksum);
            views.push(view.clone());
            if tick == header.stop {
                break;
            }
            tick = next(tick, header.stop);
        }
        if !stream.is_empty() || history.digest() != header.history_sha256 {
            return Err(invalid("Recorded history mismatch"));
        }
        Ok(Self {
            header,
            views,
            full,
        })
    }
    pub fn plan(&self) -> &Plan {
        &self.header.plan
    }
    pub fn slot(&self) -> u8 {
        self.header.slot
    }
    pub fn views(&self) -> &[View] {
        &self.views
    }
    pub fn at(&self, tick: u32) -> Option<&View> {
        self.views
            .binary_search_by_key(&tick, View::tick)
            .ok()
            .map(|i| &self.views[i])
    }
    pub fn summary(&self) -> Value {
        let h = &self.header;
        json!({"format":"RWV1","slot":h.slot,"from":h.start,"stop":h.stop,
        "history_sha256":h.history_sha256,"views":self.views.len(),"full":self.full,
        "publication":h.publication,"source":if h.publication.is_some(){"received"}else{"reference"}})
    }
    pub fn verify(&self) -> io::Result<()> {
        let mut world = World::new(self.header.plan.clone()).map_err(invalid)?;
        for view in &self.views {
            world.advance_to(view.tick()).map_err(invalid)?;
            if &View::sample(&world, self.header.slot).map_err(invalid)? != view {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("First divergent view at tick {}", view.tick()),
                ));
            }
        }
        Ok(())
    }
}
