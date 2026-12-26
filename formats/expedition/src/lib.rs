//! A verified four-seat expedition shared by the headless runner and Windows player.
pub mod book;
pub mod game;
mod mission;
mod output;
pub mod plan;
pub mod ranges;
mod record;
mod terrain;
mod turns;

pub use output::publish;
use record::{Reader, hash_bytes};
use taktvale_action::{
    frontier::{
        Camp, Events, Game, Journal, MAX_TICKS, Progress, Stage,
        crew::{Placement, Recording},
    },
    space3::{Position, WorldAnchor, WorldTick},
};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const FORMAT: &str = "TVTRIP01";
pub const MAX_PRODUCT: usize = 128 * 1024;
const _: () = assert!(MAX_TICKS <= u16::MAX as u32);
const HEADER: usize = 16;

pub struct Loaded {
    pub recording: Recording,
    pub placement: Option<Placement>,
    pub stage: Stage,
    pub progress: Progress,
    pub camp: Camp,
    pub finished: bool,
    pub input_bytes: usize,
    pub input_encoding: &'static str,
}

pub fn identity(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Verify the original local or placed save, then check the exact round trip.
pub fn cook(recording: &Recording) -> Result<Vec<u8>> {
    let save = recording.local();
    let placement = match recording {
        Recording::Local(local) => {
            local.verify()?;
            None
        }
        Recording::Placed(world) => {
            let checked = world.verify()?;
            Some(Placement {
                anchor: checked.anchor(),
                first_tick: checked.first_tick(),
            })
        }
    };
    let mut bytes = Vec::new();
    bytes.extend(FORMAT.as_bytes());
    bytes.extend(save.tick.to_le_bytes());
    bytes.extend([u8::from(placement.is_some()), 0, 0, 0]);
    debug_assert_eq!(bytes.len(), HEADER);
    for id in [&save.source, &save.trace, &save.state] {
        bytes.extend(hash_bytes(id)?);
    }
    if let Some(p) = placement {
        for axis in p.anchor.origin().world() {
            bytes.extend(axis.to_le_bytes());
        }
        bytes.extend(p.first_tick.0.to_le_bytes());
    }
    mission::write(&save.mission, &mut bytes)?;
    let encoding = turns::write(save, &mut bytes)?;
    bytes[13] = encoding;
    if bytes.len() > MAX_PRODUCT {
        return Err("product_limit");
    }
    if &open(&bytes, &identity(&bytes))?.recording != recording {
        return Err("cook_mismatch");
    }
    Ok(bytes)
}

pub fn open(bytes: &[u8], expected: &str) -> Result<Loaded> {
    replay(bytes, expected, (), |_, _, _| {}).map(|(loaded, ())| loaded)
}

/// Collect a local index during replay. Publish observations only after success.
/// Each call receives the post-step state and events for the accepted input.
pub fn replay<T>(
    bytes: &[u8],
    expected: &str,
    mut scratch: T,
    mut observe: impl FnMut(&mut T, &Game, &Events),
) -> Result<(Loaded, T)> {
    if bytes.len() > MAX_PRODUCT {
        return Err("product_limit");
    }
    if hash_bytes(expected)? != *blake3::hash(bytes).as_bytes() {
        return Err("product_digest");
    }
    let mut r = Reader(bytes);
    if r.take(8)? != FORMAT.as_bytes() {
        return Err("product_version");
    }
    let count = r.number()?;
    let [placed, encoding, reserved, flags] = r.array()?;
    if placed > 1 || reserved != 0 || flags != 0 {
        return Err("product_flags");
    }
    if count > MAX_TICKS {
        return Err("turn_count");
    }
    let [source, trace, state] = [r.array::<32>()?, r.array::<32>()?, r.array::<32>()?];
    let placement = if placed == 1 {
        let mut origin = [0; 3];
        for v in &mut origin {
            *v = i64::from_le_bytes(r.array()?);
        }
        let anchor = WorldAnchor::new(Position::new(origin).map_err(|_| "invalid_anchor")?);
        let first_tick = WorldTick(u64::from_le_bytes(r.array()?));
        first_tick
            .0
            .checked_add(u64::from(count))
            .ok_or("world_tick_overflow")?;
        Some(Placement { anchor, first_tick })
    } else {
        None
    };
    let mission = mission::read(&mut r)?;
    if count > mission.ticks {
        return Err("turn_count");
    }
    let turns = turns::Turns {
        bytes: r.0,
        count,
        encoding,
    };
    turns.validate()?;
    let mut log = Journal::new(mission)?;
    if hash_bytes(&log.game().mission().digest())? != source {
        return Err("mission_changed");
    }
    turns.play(|cmd| {
        let events = log.step(cmd)?;
        observe(&mut scratch, log.game(), &events);
        Ok(())
    })?;
    let stage = log.game().state().stage;
    let progress = log.game().state().progress.clone();
    let camp = log.game().state().camp;
    let finished = log.game().finished();
    let recording = Recording::capture(log, placement).map_err(|_| "invalid_placement")?;
    let save = recording.local();
    if save.tick != count || hash_bytes(&save.trace)? != trace || hash_bytes(&save.state)? != state
    {
        return Err("replay_diverged");
    }
    Ok((
        Loaded {
            recording,
            placement,
            stage,
            progress,
            camp,
            finished,
            input_bytes: turns.bytes.len(),
            input_encoding: if encoding == turns::RUNS {
                "runs"
            } else {
                "dense"
            },
        },
        scratch,
    ))
}
