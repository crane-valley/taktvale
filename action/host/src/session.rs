//! One host and its guests replay the same journal. The host alone extends it.
mod guest;
mod server;
#[cfg(test)]
mod tests;
mod wire;

use crate::{
    journal::{Hash, World},
    replication::Scene,
};
pub use guest::{Guest, News};
pub use server::{Request, Session, Taken, Terms};
use sha2::{Digest, Sha256};
use std::{
    thread,
    time::{Duration, Instant},
};
pub use wire::{MAX_BODY, PROTOCOL, Refusal};

/// A world that a host can show to observers without its history.
pub trait Hosted: World {
    fn show(&self, at: u64, to: &mut dyn FnMut(&dyn Scene));
}

/// Two builds with the same identity speak the same protocol and play by the same rules.
pub fn identity<W: World>() -> Hash {
    Sha256::new()
        .chain_update(b"taktvale session")
        .chain_update(PROTOCOL.to_le_bytes())
        .chain_update(W::FORMAT)
        .chain_update(W::RULES)
        .finalize()
        .into()
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, PartialEq, Eq)]
pub struct Traffic {
    pub joined: u32,
    pub rejected: u32,
    pub lost: u32,
    pub received: u64,
    pub sent: u64,
    pub catchup: u64,
    pub receipts: u32,
}

/// Waits between two looks at the sockets, longer the longer nothing happened.
pub struct Idle(Instant);

impl Default for Idle {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Idle {
    pub fn rest(&mut self, active: bool, until: Option<Instant>) {
        let now = Instant::now();
        if active {
            self.0 = now;
        }
        let quiet = now - self.0;
        if quiet < Duration::from_micros(300) {
            return thread::yield_now();
        }
        let pause = if quiet < Duration::from_millis(200) {
            Duration::from_millis(1)
        } else {
            Duration::from_millis(5)
        };
        let left = until.map_or(pause, |until| until.saturating_duration_since(now));
        thread::sleep(pause.min(left));
    }
}
