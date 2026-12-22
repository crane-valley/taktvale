//! Store just the state that can change. Home, species and ID follow from
//! the checked plan, the region key and the original slot within the herd.
use super::{MAX_PAGES, invalid};
use crate::{
    publication::Files,
    space3::METRE,
    wilds::{Body, Coord, Dormant, Motion, SIDE, herd},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

const WIDTH: usize = 11;
const MAX_SWAPS: u32 = 32768;
const SCRATCH: &str = "sleep.tmp";

pub(super) fn page_size(density: u8) -> usize {
    WIDTH * usize::from(density)
}

pub(super) fn encode(animals: &[Body]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(animals.len() * WIDTH);
    for animal in animals {
        for p in animal.local {
            bytes.extend(p.to_le_bytes());
        }
        bytes.extend(animal.heading.map(|v| v as u8));
        bytes.push(animal.motion as u8);
    }
    bytes
}

pub(super) fn decode(key: Coord, seed: u32, density: u8, bytes: &[u8]) -> io::Result<Vec<Body>> {
    if bytes.len() != page_size(density) {
        return Err(invalid("Wrong herd size"));
    }
    let mut animals = herd::populate(key, seed, density);
    for (animal, row) in animals.iter_mut().zip(bytes.as_chunks::<WIDTH>().0) {
        animal.local = [
            i32::from_le_bytes(row[..4].try_into().unwrap()),
            i32::from_le_bytes(row[4..8].try_into().unwrap()),
        ];
        animal.heading = [row[8] as i8, row[9] as i8];
        animal.motion = match row[10] {
            0 => Motion::Rest,
            1 => Motion::Walk,
            2 => Motion::Flee,
            _ => return Err(invalid("Invalid animal motion")),
        };
        let margin = METRE as i32;
        if animal
            .local
            .iter()
            .any(|v| !(margin..=SIDE - margin).contains(v))
            || animal.heading == [0, 0]
            || animal.heading.iter().any(|v| !(-1..=1).contains(v))
        {
            return Err(invalid("Invalid animal pose"));
        }
    }
    Ok(animals)
}

#[derive(Clone, Copy)]
enum Source {
    Saved(u32),
    Scratch(u32),
}

struct Page {
    source: Source,
    digest: [u8; 32],
}

#[derive(Default, Debug, Serialize)]
pub(super) struct Traffic {
    pub parks: u32,
    pub wakes_from_save: u32,
    pub wakes_from_scratch: u32,
    pub scratch_slots: u32,
    pub scratch_bytes_written: u64,
    pub wake_bytes_read: u64,
}

pub(super) struct Cache<'a> {
    files: &'a Files,
    seed: u32,
    density: u8,
    base: Option<File>,
    scratch: Option<File>,
    free: Vec<u32>,
    pub traffic: Traffic,
    pages: BTreeMap<Coord, Page>,
}

impl<'a> Cache<'a> {
    pub fn new(files: &'a Files, seed: u32, density: u8) -> Self {
        Self {
            files,
            seed,
            density,
            base: None,
            scratch: None,
            free: Vec::new(),
            traffic: Traffic::default(),
            pages: BTreeMap::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.pages.len()
    }
    pub fn attach(&mut self, file: File) {
        self.base = Some(file);
    }
    pub fn register(&mut self, key: Coord, index: u32, bytes: &[u8]) {
        self.pages.insert(
            key,
            Page {
                source: Source::Saved(index),
                digest: Sha256::digest(bytes).into(),
            },
        );
    }

    pub fn entry_bytes(&self) -> usize {
        self.pages.len() * std::mem::size_of::<(Coord, Page)>()
    }

    pub fn fetch(&mut self, key: Coord) -> io::Result<Vec<Body>> {
        let page = self
            .pages
            .get(&key)
            .ok_or_else(|| invalid("Missing herd"))?;
        let (file, index) = match page.source {
            Source::Saved(i) => (&mut self.base, i),
            Source::Scratch(i) => (&mut self.scratch, i),
        };
        let file = file
            .as_mut()
            .ok_or_else(|| invalid("Missing wildlife file"))?;
        let mut bytes = vec![0; page_size(self.density)];
        file.seek(SeekFrom::Start(u64::from(index) * bytes.len() as u64))?;
        file.read_exact(&mut bytes)?;
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != page.digest {
            return Err(invalid("Herd changed on disk"));
        }
        decode(key, self.seed, self.density, &bytes)
    }

    pub fn visit(
        &mut self,
        mut consume: impl FnMut(Coord, &[Body]) -> io::Result<()>,
    ) -> io::Result<()> {
        let keys: Vec<_> = self.pages.keys().copied().collect();
        for key in keys {
            consume(key, &self.fetch(key)?)?;
        }
        Ok(())
    }
}

impl Dormant for Cache<'_> {
    type Error = io::Error;
    fn park(&mut self, key: Coord, animals: Vec<Body>) -> io::Result<()> {
        if self.pages.len() >= MAX_PAGES
            || self.pages.contains_key(&key)
            || self.traffic.parks >= MAX_SWAPS
        {
            return Err(invalid("Dormant herd limit"));
        }
        if self.scratch.is_none() {
            self.scratch = Some(self.files.replace_open(SCRATCH, &[])?);
        }
        let index = self.free.pop().unwrap_or_else(|| {
            let n = self.traffic.scratch_slots;
            self.traffic.scratch_slots += 1;
            n
        });
        let bytes = encode(&animals);
        let file = self.scratch.as_mut().unwrap();
        file.seek(SeekFrom::Start(u64::from(index) * bytes.len() as u64))?;
        file.write_all(&bytes)?;
        self.pages.insert(
            key,
            Page {
                source: Source::Scratch(index),
                digest: Sha256::digest(&bytes).into(),
            },
        );
        self.traffic.parks += 1;
        self.traffic.scratch_bytes_written += bytes.len() as u64;
        Ok(())
    }
    fn wake(&mut self, key: Coord) -> io::Result<Option<Vec<Body>>> {
        if !self.pages.contains_key(&key) {
            return Ok(None);
        }
        let animals = self.fetch(key)?;
        match self.pages.remove(&key).unwrap().source {
            Source::Saved(_) => self.traffic.wakes_from_save += 1,
            Source::Scratch(i) => {
                self.free.push(i);
                self.traffic.wakes_from_scratch += 1;
            }
        }
        self.traffic.wake_bytes_read += page_size(self.density) as u64;
        Ok(Some(animals))
    }
}
