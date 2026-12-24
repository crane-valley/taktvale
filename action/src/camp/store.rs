//! A single-writer local settlement with bounded recovery and a durable receipt sink.
mod codec;
mod construction;
mod freight;
use crate::publication as files;
pub use construction::Construction;
pub use freight::Delivery;
mod image;
mod project;
pub mod session;
#[cfg(test)]
mod tests;

use super::*;
use codec::{Frame, Kind};
use files::{Files, Reader};
impl Reader {
    fn get(&self, name: &str, kind: Kind) -> io::Result<Vec<u8>> {
        self.read(name, kind.limit())
    }
}
use image::{Event, Image, MAX_INPUTS};
use std::{io, path::Path};

type Hash = [u8; 32];
const GAP: u64 = 32;
const RETAIN: u64 = 3;
const HEAD: &str = "head.tvc";
fn snapshot(group: u64) -> String {
    format!("checkpoint-{}.tvc", group % (RETAIN + 1))
}
fn delta(relative: u64) -> String {
    format!("change-{:02}.tvc", relative % (GAP * RETAIN))
}
fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    origin: u64,
    image: Hash,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    event: Event,
    result: Hash,
    image: Hash,
}

fn change_bytes(
    event: Event,
    result: &Reply,
    image: Hash,
    at: u64,
    link: Hash,
) -> io::Result<Vec<u8>> {
    codec::encode(
        Kind::Change,
        at,
        link,
        &Change {
            event,
            result: codec::hash(result)?,
            image,
        },
    )
}

struct Pending {
    next: Image,
    result: Reply,
    image: Hash,
    bytes: Vec<u8>,
    tip: Hash,
    #[cfg(test)]
    notification: bool,
}

fn prepare_event(current: &Image, ordinal: u64, link: Hash, event: Event) -> io::Result<Pending> {
    let mut next = current.clone();
    let result = next.apply(event)?;
    let at = ordinal + 1;
    let image = codec::hash(&next)?;
    let bytes = change_bytes(event, &result, image, at, link)?;
    let tip = bytes[bytes.len() - 32..].try_into().unwrap();
    Ok(Pending {
        next,
        result,
        image,
        bytes,
        tip,
        #[cfg(test)]
        notification: matches!(event, Event::Deliver(_)),
    })
}

struct Recovery {
    image: Image,
    checkpoint: u64,
    repairs: Vec<(String, Vec<u8>)>,
}

fn recover(files: &Reader, head: &Frame<Head>, group: u64) -> io::Result<Recovery> {
    let origin = head.item.origin;
    let checkpoint = origin + group * GAP;
    #[cfg(test)]
    files::faults::point(&snapshot(group), "read_checkpoint")
        .map_err(|_| invalid("Unreadable checkpoint"))?;
    let start: Frame<Image> = codec::decode(
        Kind::Snapshot,
        &files.get(&snapshot(group), Kind::Snapshot)?,
    )?;
    if start.at != checkpoint {
        return Err(invalid("Checkpoint belongs to a different revision"));
    }
    let mut image = start.item;
    image.validate(checkpoint)?;
    let mut tip = start.link;
    let mut repairs = vec![];
    for at in checkpoint + 1..=head.at {
        let index = at - origin;
        let change: Frame<Change> =
            codec::decode(Kind::Change, &files.get(&delta(index), Kind::Change)?)?;
        if change.at != at || change.link != tip {
            return Err(invalid("Unexpected settlement history"));
        }
        let result = image.apply(change.item.event)?;
        if codec::hash(&result)? != change.item.result || codec::hash(&image)? != change.item.image
        {
            return Err(invalid("Settlement replay mismatch"));
        }
        tip = change.seal;
        if index.is_multiple_of(GAP) {
            repairs.push((
                snapshot(index / GAP),
                codec::encode(Kind::Snapshot, at, tip, &image)?,
            ));
        }
    }
    if tip != head.link || codec::hash(&image)? != head.item.image {
        return Err(invalid("Settlement head mismatch"));
    }
    image.validate(head.at)?;
    Ok(Recovery {
        image,
        checkpoint,
        repairs,
    })
}

/// Keep this handle for the lifetime of the host. Reopen after an I/O error.
pub struct Store {
    files: Files,
    image: Image,
    at: u64,
    origin: u64,
    tip: Hash,
    checkpoint: u64,
    replayed: u64,
    repairs: Vec<(String, Vec<u8>)>,
    poisoned: bool,
}

impl Store {
    pub fn create(root: &Path, map: Map) -> io::Result<Self> {
        let image = Image::start(map)?;
        Self::init(root, 0, codec::hash(&image)?, image)
    }
    fn init(root: &Path, at: u64, tip: Hash, image: Image) -> io::Result<Self> {
        image.validate(at)?;
        let head = Head {
            origin: at,
            image: codec::hash(&image)?,
        };
        let snap = codec::encode(Kind::Snapshot, at, tip, &image)?;
        let bytes = codec::encode(Kind::Head, at, tip, &head)?;
        let files = Files::acquire(root, true)?;
        files.publish(&snapshot(0), &snap)?;
        files.publish(HEAD, &bytes)?;
        Ok(Self {
            files,
            image,
            at,
            origin: at,
            tip,
            checkpoint: at,
            replayed: 0,
            repairs: vec![],
            poisoned: false,
        })
    }
    pub fn open(root: &Path) -> io::Result<Self> {
        let files = Files::acquire(root, false)?;
        let (head, recovered) = Self::read_head(files.reader())?;
        Ok(Self::attach(files, head, recovered))
    }
    fn attach(files: Files, head: Frame<Head>, recovered: Recovery) -> Self {
        Self {
            files,
            image: recovered.image,
            at: head.at,
            origin: head.item.origin,
            tip: head.link,
            checkpoint: recovered.checkpoint,
            replayed: head.at - recovered.checkpoint,
            repairs: recovered.repairs,
            poisoned: false,
        }
    }
    fn read_head(files: &Reader) -> io::Result<(Frame<Head>, Recovery)> {
        let head: Frame<Head> = codec::decode(Kind::Head, &files.get(HEAD, Kind::Head)?)?;
        let at = head.at;
        let origin = head.item.origin;
        if origin > at || at > 2 * MAX_INPUTS {
            return Err(invalid("Invalid settlement head"));
        }
        let latest = (at - origin) / GAP;
        for group in (latest.saturating_sub(RETAIN - 1)..=latest).rev() {
            match recover(files, &head, group) {
                Ok(r) => return Ok((head, r)),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Err(invalid("Cannot recover committed settlement"))
    }
    pub fn import(file: &Path, new_root: &Path) -> io::Result<Self> {
        let data = files::read(file, Kind::Transfer.limit())?;
        let f: Frame<Image> = codec::decode(Kind::Transfer, &data)?;
        Self::init(new_root, f.at, f.link, f.item)
    }
    /// The same validated transfer bytes as a file export.
    pub fn transfer(&self) -> io::Result<Vec<u8>> {
        self.check()?;
        codec::encode(Kind::Transfer, self.at, self.tip, &self.image)
    }
    pub fn export(&self, new_file: &Path) -> io::Result<()> {
        files::export(&self.files, new_file, &self.transfer()?)
    }
    /// Reserve a new directory for a derived product while this writer holds
    /// the source lock. A product can never be placed inside its source.
    pub fn create_export_directory(&self, path: &Path) -> io::Result<()> {
        self.check()?;
        self.files.outside(path)?;
        std::fs::create_dir(path)
    }
    pub fn camp(&self) -> &Camp {
        &self.image.camp
    }
    pub fn cursor(&self) -> u64 {
        self.image.cursor
    }
    pub fn tip(&self) -> String {
        codec::hex(self.tip)
    }
    pub fn view(&self) -> serde_json::Value {
        serde_json::json!({"storage":2,"ordinal":self.at,"origin":self.origin,
            "cursor":self.cursor(),"tip":self.tip(),"receivers":self.image.receivers,
            "opened":{"checkpoint":self.checkpoint,"replayed":self.replayed},
            "requires_reopen":self.poisoned,"world":self.camp().view()})
    }
    fn check(&self) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other("Discard writer and reopen settlement"));
        }
        Ok(())
    }
    fn expect(&self, tip: &str) -> io::Result<()> {
        self.check()?;
        if self.tip() != tip {
            return Err(invalid("Stale settlement tip"));
        }
        Ok(())
    }
    fn publish(&mut self, event: Event) -> io::Result<Reply> {
        let change = self.prepare(event)?;
        self.commit(change)
    }
    fn prepare(&self, event: Event) -> io::Result<Pending> {
        prepare_event(&self.image, self.at, self.tip, event)
    }
    fn commit(&mut self, change: Pending) -> io::Result<Reply> {
        let Pending {
            next,
            result,
            image,
            bytes,
            tip,
            #[cfg(test)]
            notification,
        } = change;
        let at = self.at + 1;
        let index = at - self.origin;
        let head = codec::encode(
            Kind::Head,
            at,
            tip,
            &Head {
                origin: self.origin,
                image,
            },
        )?;

        self.poisoned = true;
        for (name, repaired) in self.repairs.drain(..) {
            self.files.publish(&name, &repaired)?;
        }
        self.files.publish(&delta(index), &bytes)?;
        if index.is_multiple_of(GAP) {
            self.files.publish(
                &snapshot(index / GAP),
                &codec::encode(Kind::Snapshot, at, tip, &next)?,
            )?;
        }
        self.files.publish(HEAD, &head)?;
        #[cfg(test)]
        if notification {
            files::faults::point(HEAD, "delivered")?;
        }
        self.image = next;
        self.tip = tip;
        self.at = at;
        self.poisoned = false;
        Ok(result)
    }
    fn apply(&mut self, input: Input) -> io::Result<Reply> {
        if let Some(key) = self.image.delivery(input) {
            self.publish(Event::Deliver(key))?;
        }
        self.publish(Event::Input(input))
    }
    pub fn step(&mut self, expected_tip: &str, input: Input) -> io::Result<Reply> {
        self.expect(expected_tip)?;
        self.apply(input)
    }
    /// Consume a bounded number of receipts in player and sequence order.
    pub fn notify(&mut self, expected_tip: &str, limit: usize) -> io::Result<usize> {
        self.expect(expected_tip)?;
        if !(1..=HISTORY).contains(&limit) {
            return Err(invalid("Invalid notification limit"));
        }
        for i in 0..limit {
            let Some(r) = self
                .camp()
                .progress()
                .into_iter()
                .find_map(|p| p.next_notification)
            else {
                return Ok(i);
            };
            self.apply(Input::Ack(r.request.id))?;
        }
        Ok(limit)
    }
    /// Resume only a matching input history. The stop is an absolute input count.
    pub fn run_plan(&mut self, plan: &Plan, stop: usize) -> io::Result<()> {
        self.check()?;
        if self.camp().map() != &plan.map
            || plan.inputs.len() > MAX_ACTIONS
            || stop > plan.inputs.len()
            || (stop as u64) < self.cursor()
            || !plan.inputs.iter().all(Input::valid)
            || codec::json(plan)?.len() > MAX_BYTES
        {
            return Err(invalid("Incompatible settlement plan"));
        }
        let cursor = self.cursor() as usize;
        let prefix = plan.inputs[..cursor]
            .iter()
            .try_fold(Image::seed(&plan.map)?, codec::extend)?;
        if prefix != self.image.prefix {
            return Err(invalid("Different settlement input history"));
        }
        for &input in &plan.inputs[cursor..stop] {
            self.apply(input)?;
        }
        Ok(())
    }
}
