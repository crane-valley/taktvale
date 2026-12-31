mod guest;
mod observe;
mod party;
mod project;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;

use crate::frontier::{Commands, Game, Input};
pub use crate::frontier::{Log, Placement, Recording, Timeline};
pub use guest::Guest;
pub use observe::SCOPE;
pub use party::{Host, Traffic};
use std::{io, path::Path, time::Duration};
use taktvale_host::{invalid, publication};

const GUIDED: u8 = u8::MAX;
const LEAD: u32 = 5;
const SILENCE: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub commands: Commands,
    pub players: u8,
}

pub trait Voyage: Sized {
    fn game(&self) -> &Game;
    fn boundary(&self) -> u32;
    fn done(&self) -> bool;
    fn recording(&self) -> io::Result<Recording>;
    fn advance_to(&mut self, boundary: u32) -> io::Result<()>;
    fn export_recording(&self, path: &Path) -> io::Result<()>;
}

impl Voyage for Log {
    fn game(&self) -> &Game {
        self.world().game()
    }

    fn boundary(&self) -> u32 {
        self.game().state().tick
    }

    fn done(&self) -> bool {
        self.world().done()
    }

    fn recording(&self) -> io::Result<Recording> {
        self.ready()?;
        self.world().recording()
    }

    fn advance_to(&mut self, boundary: u32) -> io::Result<()> {
        if boundary < self.boundary() {
            return Err(invalid("This expedition has passed that boundary"));
        }
        let mut ahead = self.copy()?;
        while ahead.boundary() < boundary {
            if ahead.done() {
                return Err(invalid("This expedition ends before that boundary"));
            }
            ahead.append(&[ahead.game().scripted()])?;
        }
        self.follow(&ahead)
    }

    fn export_recording(&self, path: &Path) -> io::Result<()> {
        let files = self
            .files()
            .ok_or_else(|| invalid("Expected a stored expedition"))?;
        publication::export(files, path, &serde_json::to_vec(&self.recording()?)?)
    }
}
