//! Portable local saves and placed world checkpoints share the input stream.
use super::*;
use crate::{
    frontier::{
        Events,
        world::{MAX_WORLD_SAVE, WorldJournal, WorldSave},
    },
    space3::{WorldAnchor, WorldTick},
};

/// A fixed mapping for the lifetime of this expedition, including reconnects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub anchor: WorldAnchor,
    pub first_tick: WorldTick,
}

impl Placement {
    fn bind(self, domain: &[u8], local: [u8; 32]) -> [u8; 32] {
        let mut hash = Sha256::new().chain_update(domain).chain_update(local);
        for axis in self.anchor.origin().world() {
            hash.update(axis.to_le_bytes());
        }
        hash.update(self.first_tick.0.to_le_bytes());
        hash.finalize().into()
    }

    pub(super) fn mission(self, id: [u8; 32]) -> [u8; 32] {
        self.bind(b"taktvale-emberford-party-placed-v1\0", id)
    }

    /// For a mirror replaying the admitted commands on its local clocks.
    pub fn stamp(self, game: &Game) -> [u8; 32] {
        self.bind(b"taktvale-emberford-sync-placed-v1\0", stamp(game))
    }
}

/// Keep the original envelope on disk. Plain inputs never acquire a default anchor.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Recording {
    Local(Save),
    Placed(WorldSave),
}

impl Recording {
    pub fn read(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_WORLD_SAVE {
            return Err(invalid("input_limit"));
        }
        let shape: serde_json::Value = serde_json::from_slice(bytes)?;
        if shape.get("expedition").is_some() || shape.get("anchor").is_some() {
            WorldSave::read(bytes).map(Self::Placed).map_err(invalid)
        } else {
            Save::read(bytes).map(Self::Local).map_err(invalid)
        }
    }

    pub fn local(&self) -> &Save {
        match self {
            Self::Local(save) => save,
            Self::Placed(world) => world.expedition(),
        }
    }

    pub fn capture(journal: Journal, placement: Option<Placement>) -> io::Result<Self> {
        Timeline::at(journal, placement)?.recording()
    }

    pub(super) fn verify(&self) -> io::Result<Timeline> {
        match self {
            Self::Local(save) => save.verify().map(Timeline::Local),
            Self::Placed(save) => save.verify().map(Timeline::Placed),
        }
        .map_err(invalid)
    }

    pub fn restore(&self) -> io::Result<Log> {
        Log::from_timeline(self.verify()?)
    }

    pub fn scripted_end(&self) -> io::Result<Self> {
        let mut sim = self.verify()?;
        while !sim.game().finished() {
            sim.step(sim.game().scripted())?;
        }
        sim.recording()
    }
}

pub(super) enum Timeline {
    Local(Journal),
    Placed(WorldJournal),
}

impl Timeline {
    pub(super) fn at(journal: Journal, placement: Option<Placement>) -> io::Result<Self> {
        match placement {
            None => Ok(Self::Local(journal)),
            Some(p) => WorldJournal::new(journal, p.anchor, p.first_tick)
                .map(Self::Placed)
                .map_err(invalid),
        }
    }

    pub(super) fn local(&self) -> &Journal {
        match self {
            Self::Local(journal) => journal,
            Self::Placed(world) => world.local(),
        }
    }

    pub(super) fn game(&self) -> &Game {
        self.local().game()
    }

    pub(super) fn world(&self) -> Option<&WorldJournal> {
        match self {
            Self::Local(_) => None,
            Self::Placed(world) => Some(world),
        }
    }

    pub(super) fn placement(&self) -> Option<Placement> {
        self.world().map(|world| Placement {
            anchor: world.anchor(),
            first_tick: world.first_tick(),
        })
    }

    pub(super) fn step(&mut self, inputs: Commands) -> io::Result<Events> {
        match self {
            Self::Local(journal) => journal.step(inputs),
            Self::Placed(world) => world.step(inputs),
        }
        .map_err(invalid)
    }

    pub(super) fn recording(&self) -> io::Result<Recording> {
        match self {
            Self::Local(journal) => Ok(Recording::Local(journal.save())),
            Self::Placed(world) => world.save().map(Recording::Placed).map_err(invalid),
        }
    }
}
