//! Three separately spaced records. A new step overwrites only the oldest
//! or an unused record. Never assume the filesystem writes a record atomically.
use super::{MAX, SLOTS, Store, encode, invalid, regular};
use crate::{Arena, SAVE_BYTES};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

pub(super) const NAME: &str = "world.ring";
const STRIDE: usize = 4096;
const LENGTH: usize = STRIDE * SLOTS.len();
const _: () = assert!(MAX <= STRIDE);

fn placeholder() -> Vec<u8> {
    // Keep the outer magic identical to a populated record across a torn write.
    encode(b"TVW1", 1, &[0; SAVE_BYTES])
}

pub(super) struct Ring(File);

impl Ring {
    pub(super) fn create(store: &Store, arena: Arena) -> io::Result<Self> {
        let mut data = vec![0; LENGTH];
        data[..MAX].copy_from_slice(&encode(b"TVW1", 1, &arena.save()));
        for row in data.as_chunks_mut::<STRIDE>().0.iter_mut().skip(1) {
            row[..MAX].copy_from_slice(&placeholder());
        }
        store.publish(NAME, &data)?;
        Self::open(store)
    }

    pub(super) fn open(store: &Store) -> io::Result<Self> {
        let path = store.dir.join(NAME);
        if !regular(&path)? {
            return Err(invalid("Missing checkpoint ring"));
        }
        let f = File::options().read(true).write(true).open(path)?;
        if f.metadata()?.len() != LENGTH as u64 {
            return Err(invalid("Invalid checkpoint ring length"));
        }
        Ok(Self(f))
    }

    fn position(&mut self, index: usize) -> io::Result<()> {
        if index >= SLOTS.len() {
            return Err(invalid("Invalid ring index"));
        }
        self.0.seek(SeekFrom::Start((index * STRIDE) as u64))?;
        Ok(())
    }

    fn read_record(&mut self, index: usize) -> io::Result<[u8; MAX]> {
        self.position(index)?;
        let mut bytes = [0; MAX];
        self.0.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    pub(super) fn read(&mut self, index: usize) -> io::Result<Vec<u8>> {
        let bytes = self.read_record(index)?;
        if bytes.as_slice() == placeholder() {
            return Ok(encode(b"TVP1", 1, &[]));
        }
        Ok(bytes.to_vec())
    }

    pub(super) fn write(&mut self, index: usize, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() != MAX {
            return Err(invalid("Invalid checkpoint size"));
        }
        self.position(index)?;
        self.0.write_all(bytes)?;
        self.0.sync_all()?;
        if self.read_record(index)? != bytes {
            return Err(invalid("Ring write verification failed"));
        }
        Ok(())
    }
}
