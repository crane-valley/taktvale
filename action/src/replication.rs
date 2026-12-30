mod live;
mod projection;
#[cfg(test)]
mod tests;
mod wire;

use crate::{binary, camp, frontier};
pub(crate) use live::Feed;
pub use live::{Sample, Subscriber};
pub use projection::{Actor, Kind, Phase, View};
use serde::Serialize;
use std::{collections::VecDeque, io};

pub const MAX_BYTES: usize = 512;
pub const MIN_BYTES: usize = wire::HEADER + wire::ROW;
pub const HISTORY: usize = 8;
pub const DEFAULT_GRACE: std::time::Duration = std::time::Duration::from_millis(250);
pub const ACK_BYTES: usize = 20;

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Game {
    Emberford = 1,
    Alder = 2,
}

#[derive(Clone, Copy)]
pub enum Source<'a> {
    Emberford(&'a frontier::Game),
    Alder(&'a camp::Camp, u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Subscription {
    game: Game,
    seat: u8,
    budget: usize,
}

impl Subscription {
    pub fn new(game: Game, seat: u8, budget: usize) -> io::Result<Self> {
        if !(1..=4).contains(&seat) || !(MIN_BYTES..=MAX_BYTES).contains(&budget) {
            return Err(invalid("Invalid observation seat or byte budget"));
        }
        Ok(Self { game, seat, budget })
    }

    fn capacity(self) -> usize {
        (self.budget - wire::HEADER) / wire::ROW
    }
}

#[derive(Clone, Copy)]
pub struct Channel {
    subscription: Subscription,
    id: u64,
}

impl Channel {
    pub fn new(subscription: Subscription, id: u64) -> io::Result<Self> {
        if id == 0 {
            return Err(invalid("Missing observation connection"));
        }
        Ok(Self { subscription, id })
    }
}

struct Entry {
    sequence: u32,
    digest: [u8; 8],
    view: View,
}

#[derive(Default)]
struct Window(VecDeque<Entry>);

impl Window {
    fn get(&self, sequence: u32) -> Option<&Entry> {
        self.0.iter().find(|v| v.sequence == sequence)
    }

    fn push(&mut self, entry: Entry) {
        if self.0.len() == HISTORY {
            self.0.pop_front();
        }
        self.0.push_back(entry);
    }
}

pub struct Publisher {
    channel: Channel,
    sequence: u32,
    confirmed: u32,
    sampled: u64,
    sent: Window,
}

impl Publisher {
    pub fn new(channel: Channel) -> Self {
        Self {
            channel,
            sequence: 0,
            confirmed: 0,
            sampled: 0,
            sent: Window::default(),
        }
    }

    pub fn acknowledge(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut r = binary::Reader::new(bytes);
        if r.u64()? != self.channel.id {
            return Err(invalid("Wrong observation acknowledgement channel"));
        }
        let sequence = r.u32()?;
        let digest = r.array::<8>()?;
        r.finish()?;
        if sequence == 0 && digest == [0; 8] {
            self.refresh();
        } else if sequence == 0 || sequence > self.sequence {
            return Err(invalid("Unsent observation"));
        } else if let Some(entry) = self.sent.get(sequence) {
            if entry.digest != digest {
                return Err(invalid("Wrong observation acknowledgement digest"));
            }
            self.confirmed = self.confirmed.max(sequence);
        }
        Ok(())
    }

    pub fn refresh(&mut self) {
        self.confirmed = 0;
        self.sent.0.clear();
    }

    // With packets in flight, even returning to the baseline must supersede a possibly
    // displayed change.
    pub fn publish(&mut self, source: Source<'_>) -> io::Result<Option<Vec<u8>>> {
        let view = self.channel.subscription.project(source)?;
        if view.at < self.sampled {
            return Err(invalid("Rewind requires a new observation channel"));
        }
        self.sampled = view.at;
        let base = self.sent.get(self.confirmed);
        if self.confirmed == self.sequence
            && base.is_some_and(|b| b.view.actors == view.actors && b.view.phase == view.phase)
        {
            return Ok(None);
        }
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| invalid("Rotate observation channel"))?;
        let (bytes, digest) = wire::encode(self.channel, sequence, &view, base)?;
        self.sent.push(Entry {
            sequence,
            digest,
            view,
        });
        self.sequence = sequence;
        Ok(Some(bytes))
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    Applied {
        sequence: u32,
        baseline: u32,
        changes: u8,
    },
    Stale,
    NeedFull,
}

pub struct Receiver {
    channel: Channel,
    received: Window,
    refresh: bool,
}

impl Receiver {
    pub fn new(channel: Channel) -> Self {
        Self {
            channel,
            received: Window::default(),
            refresh: false,
        }
    }

    pub fn view(&self) -> Option<&View> {
        self.received.0.back().map(|entry| &entry.view)
    }

    #[cfg(feature = "online-play")]
    pub(crate) fn full_bytes(&self) -> usize {
        wire::HEADER + wire::ROW * self.view().expect("Connected reader").actors.len()
    }

    pub fn request_full(&mut self) {
        self.refresh = true;
    }

    pub fn acknowledgement(&self) -> [u8; ACK_BYTES] {
        let head = self.received.0.back().filter(|_| !self.refresh);
        binary::fixed(|out| {
            out.u64(self.channel.id)?;
            out.u32(head.map_or(0, |v| v.sequence))?;
            out.put(&head.map_or([0; 8], |v| v.digest))
        })
        .expect("Fixed observation acknowledgement")
    }

    pub fn receive(&mut self, packet: &[u8]) -> io::Result<Update> {
        let header = wire::read_header(self.channel, packet)?;
        if self
            .received
            .0
            .back()
            .is_some_and(|v| v.sequence >= header.sequence)
        {
            return Ok(Update::Stale);
        }
        let base = self.received.get(header.baseline);
        if header.baseline != 0 && (base.is_none() || self.refresh) {
            self.request_full();
            return Ok(Update::NeedFull);
        }
        let entry = header.reconstruct(self.channel.subscription, packet, base)?;
        if self.view().is_some_and(|old| old.at > entry.view.at) {
            return Err(invalid("Observation time went backwards"));
        }
        self.received.push(entry);
        self.refresh = false;
        Ok(Update::Applied {
            sequence: header.sequence,
            baseline: header.baseline,
            changes: header.changes,
        })
    }
}
