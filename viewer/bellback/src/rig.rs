//! Load the encounter geometry only for the player that can draw it.
use anyhow::Result;
pub use rig::{Batch, Draw};
use std::ops::{Deref, DerefMut};
use taktvale_view::rig;

// Keep the existing player API without pulling the reference shader into the shared rig.
pub const SOURCE: &str = include_str!("../../src/expedition/rig.wgsl");

#[derive(Default)]
pub struct Book(rig::Book);

impl Book {
    pub fn new() -> Result<Self> {
        let mut book = rig::Book::travellers()?;
        book.add_with(include_bytes!("../../art/bellback.tvr"), |_| {})?;
        Ok(Self(book))
    }
}

impl Deref for Book {
    type Target = rig::Book;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Book {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
