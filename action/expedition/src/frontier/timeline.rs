use super::{
    Commands, Events, Game, Input, Journal, Mission, Save,
    world::{MAX_WORLD_SAVE, StoredAnchor, WorldJournal, WorldSave, decimal},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io;
use taktvale_host::{
    binary::{WriteResult, Writer},
    invalid,
    journal::{self, Hash, World},
    replication::Scene,
    session::Hosted,
};
use taktvale_space::{WorldAnchor, WorldTick};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub anchor: WorldAnchor,
    pub first_tick: WorldTick,
}

#[derive(Clone)]
pub enum Timeline {
    Local(Journal),
    Placed(WorldJournal),
}

pub type Log = journal::Journal<Timeline>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    mission: Mission,
    placement: Option<StoredPlacement>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredPlacement {
    anchor: StoredAnchor,
    first_tick: String,
}

impl Timeline {
    pub fn at(journal: Journal, placement: Option<Placement>) -> io::Result<Self> {
        match placement {
            None => Ok(Self::Local(journal)),
            Some(p) => WorldJournal::new(journal, p.anchor, p.first_tick)
                .map(Self::Placed)
                .map_err(invalid),
        }
    }

    pub fn begin(mission: Mission, placement: Option<Placement>) -> io::Result<Log> {
        let first = Self::at(Journal::new(mission).map_err(invalid)?, placement)?;
        Log::new(first.origin()?)
    }

    fn origin(&self) -> io::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&Start {
            mission: self.game().mission().clone(),
            placement: self.placement().map(|place| StoredPlacement {
                anchor: place.anchor.into(),
                first_tick: place.first_tick.0.to_string(),
            }),
        })?)
    }

    fn local(&self) -> &Journal {
        match self {
            Self::Local(journal) => journal,
            Self::Placed(world) => world.local(),
        }
    }

    pub fn game(&self) -> &Game {
        self.local().game()
    }

    pub fn placed(&self) -> Option<&WorldJournal> {
        match self {
            Self::Local(_) => None,
            Self::Placed(world) => Some(world),
        }
    }

    pub fn placement(&self) -> Option<Placement> {
        self.placed().map(|world| Placement {
            anchor: world.anchor(),
            first_tick: world.first_tick(),
        })
    }

    pub fn done(&self) -> bool {
        self.game().finished()
            || self
                .placed()
                .is_some_and(|world| world.world_tick().0 == u64::MAX)
    }

    pub fn step(&mut self, commands: Commands) -> io::Result<Events> {
        match self {
            Self::Local(journal) => journal.step(commands),
            Self::Placed(world) => world.step(commands),
        }
        .map_err(invalid)
    }

    pub fn recording(&self) -> io::Result<Recording> {
        match self {
            Self::Local(journal) => Ok(Recording::Local(journal.save())),
            Self::Placed(world) => world.save().map(Recording::Placed).map_err(invalid),
        }
    }
}

impl World for Timeline {
    const FORMAT: [u8; 8] = *b"EMBER-03";
    const RULES: Hash = *include_bytes!(concat!(env!("OUT_DIR"), "/rules.sha256"));
    const CHECK: u64 = 60;
    type Event = Commands;
    type Effect = Events;

    fn start(bytes: &[u8]) -> io::Result<Self> {
        let start: Start = serde_json::from_slice(bytes)?;
        let placement = start
            .placement
            .map(|place| {
                Ok(Placement {
                    anchor: place.anchor.checked()?,
                    first_tick: decimal(&place.first_tick)?,
                })
            })
            .transpose()
            .map_err(invalid)?;
        let world = Self::at(Journal::new(start.mission).map_err(invalid)?, placement)?;
        if world.origin()? != bytes {
            return Err(invalid("Noncanonical expedition start"));
        }
        Ok(world)
    }

    fn write(commands: Commands, out: &mut Writer<'_>) -> WriteResult<()> {
        let mut packed = 0;
        for (i, input) in commands.into_iter().enumerate() {
            let code = input.code().map_err(|_| io::ErrorKind::InvalidInput)?;
            packed |= u32::from(code) << (6 * i);
        }
        out.put(&packed.to_le_bytes()[..3])
    }

    fn read(bytes: &[u8]) -> io::Result<Commands> {
        let &[a, b, c] = bytes else {
            return Err(invalid("Expected one expedition turn"));
        };
        let packed = u32::from_le_bytes([a, b, c, 0]);
        let mut commands = Commands::default();
        for (i, input) in commands.iter_mut().enumerate() {
            *input = Input::unpack((packed >> (6 * i) & 63) as u8).map_err(invalid)?;
        }
        Ok(commands)
    }

    fn apply(&mut self, commands: Commands) -> io::Result<Events> {
        self.step(commands)
    }

    fn digest(&self) -> Hash {
        let game = self.game();
        Sha256::new()
            .chain_update(game.trace())
            .chain_update(game.digest())
            .finalize()
            .into()
    }
}

impl Hosted for Timeline {
    fn show(&self, _: u64, to: &mut dyn FnMut(&dyn Scene)) {
        to(self.game());
    }
}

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

    pub fn restore(&self) -> io::Result<Log> {
        let save = self.local();
        let placement = match self {
            Self::Local(_) => None,
            Self::Placed(world) => Some(world.placement().map_err(invalid)?),
        };
        let mut log = Timeline::begin(save.mission.clone(), placement)?;
        let turns = (0..save.tick)
            .map(|tick| save.at(tick))
            .collect::<Result<Vec<_>, _>>()
            .map_err(invalid)?;
        log.append(&turns)?;
        if log.world().recording()? != *self {
            return Err(invalid("replay_diverged"));
        }
        Ok(log)
    }

    pub fn scripted_end(&self) -> io::Result<Self> {
        let mut log = self.restore()?;
        while !log.world().done() {
            log.append(&[log.world().game().scripted()])?;
        }
        log.world().recording()
    }
}
