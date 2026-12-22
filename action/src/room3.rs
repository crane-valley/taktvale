//! Lantern Tor, a replayable 3D room shared by the headless tools and player.
use crate::space3::{Body, Contact, Error, Input, LIMIT, METRE, Point, Position, Solid, Space};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SAMPLE: &str = include_str!("../examples/lantern-tor.json");
pub const MAX_TICKS: usize = 3600;
pub const MAX_LEGS: usize = 128;
pub const MAX_BEACONS: usize = 16;
pub const MAX_BYTES: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Beacon {
    pub id: u8,
    pub at: Point,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    pub ticks: u16,
    pub x: i8,
    pub z: i8,
    pub jump: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub format: u8,
    pub rules: u8,
    pub content: u8,
    pub spawn: Point,
    pub return_y: i64,
    pub solids: Vec<Solid>,
    pub beacons: Vec<Beacon>,
    pub route: Vec<Leg>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct State {
    pub tick: u32,
    pub body: Body,
    pub lit: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Events {
    pub contacts: Vec<Contact>,
    pub returned: bool,
    pub collected: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Malformed,
    Version,
    Geometry(Error),
    ReturnHeight,
    Beacons,
    Route,
    Exhausted,
}

impl Reject {
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "invalid_scene",
            Self::Version => "unsupported_version",
            Self::Geometry(Error::InitialOverlap) => "initial_overlap",
            Self::Geometry(Error::RegionOverflow) => "region_overflow",
            Self::Geometry(Error::InvalidInput) => "invalid_input",
            Self::Geometry(_) => "invalid_solids",
            Self::ReturnHeight => "invalid_return_height",
            Self::Beacons => "invalid_beacons",
            Self::Route => "invalid_route",
            Self::Exhausted => "tick_overflow",
        }
    }
}

impl std::fmt::Display for Reject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for Reject {}
impl From<Error> for Reject {
    fn from(error: Error) -> Self {
        Self::Geometry(error)
    }
}

pub struct Room {
    scene: Scene,
    space: Space,
    spawn: Body,
    all: u16,
    inputs: Vec<Input>,
}

impl Room {
    pub fn read(bytes: &[u8]) -> Result<Self, Reject> {
        if bytes.len() > MAX_BYTES {
            return Err(Reject::Malformed);
        }
        let scene: Scene = serde_json::from_slice(bytes).map_err(|_| Reject::Malformed)?;
        if serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| Reject::Malformed)?
            != serde_json::json!(&scene)
        {
            return Err(Reject::Malformed);
        }
        Self::new(scene)
    }

    pub fn new(mut scene: Scene) -> Result<Self, Reject> {
        if scene.format != 1 || scene.rules != 1 || scene.content != 1 {
            return Err(Reject::Version);
        }
        if !(-LIMIT..scene.spawn[1]).contains(&scene.return_y) {
            return Err(Reject::ReturnHeight);
        }
        if scene.solids.is_empty() {
            return Err(Reject::Geometry(Error::InvalidBox));
        }
        let space = Space::new(std::mem::take(&mut scene.solids))?;
        scene.solids = space.solids().to_vec();
        let spawn = space.spawn(scene.spawn)?;
        if !(1..=MAX_BEACONS).contains(&scene.beacons.len()) {
            return Err(Reject::Beacons);
        }
        scene.beacons.sort_unstable_by_key(|b| b.id);
        let mut all = 0;
        for b in &scene.beacons {
            Position::new(b.at)?;
            if !(1..=MAX_BEACONS as u8).contains(&b.id) {
                return Err(Reject::Beacons);
            }
            let bit = 1u16 << (b.id - 1);
            if all & bit != 0 {
                return Err(Reject::Beacons);
            }
            all |= bit;
        }
        if !(1..=MAX_LEGS).contains(&scene.route.len()) {
            return Err(Reject::Route);
        }
        let mut inputs = vec![];
        for leg in &scene.route {
            if leg.ticks == 0
                || usize::from(leg.ticks) > MAX_TICKS - inputs.len()
                || !(-1..=1).contains(&leg.x)
                || !(-1..=1).contains(&leg.z)
            {
                return Err(Reject::Route);
            }
            inputs.extend((0..leg.ticks).map(|i| Input {
                x: leg.x,
                z: leg.z,
                jump: leg.jump && i == 0,
            }));
        }
        Ok(Self {
            scene,
            space,
            spawn,
            all,
            inputs,
        })
    }

    /// Translate the entire layout so its spawn is at the requested world position.
    /// This constructs a fresh room before play. The route and rules stay local to
    /// the layout, and all authored points must fit in the destination world.
    pub fn relocated(&self, spawn: Position) -> Result<Self, Reject> {
        let delta = spawn.delta_from(self.spawn.feet());
        let translate = |point| {
            Position::new(point)?
                .checked_offset(delta)
                .map(Position::world)
        };
        let mut scene = self.scene.clone();
        let [x, _, z] = scene.spawn;
        scene.return_y = translate([x, scene.return_y, z])?[1];
        scene.spawn = spawn.world();
        for solid in &mut scene.solids {
            solid.min = translate(solid.min)?;
            solid.max = translate(solid.max)?;
        }
        for beacon in &mut scene.beacons {
            beacon.at = translate(beacon.at)?;
        }
        Self::new(scene)
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn space(&self) -> &Space {
        &self.space
    }
    pub fn inputs(&self) -> &[Input] {
        &self.inputs
    }
    pub fn initial(&self) -> State {
        State {
            tick: 0,
            body: self.spawn,
            lit: 0,
        }
    }
    pub fn complete(&self, state: State) -> bool {
        state.lit == self.all
    }

    pub fn layout_id(&self) -> String {
        let s = &self.scene;
        let data = serde_json::to_vec(&(
            s.format, s.rules, s.content, s.spawn, s.return_y, &s.solids, &s.beacons,
        ))
        .unwrap();
        format!("{:x}", Sha256::digest(data))
    }

    pub fn step(&self, state: State, input: Input) -> Result<(State, Events), Reject> {
        let tick = state.tick.checked_add(1).ok_or(Reject::Exhausted)?;
        let (mut body, contacts) = self.space.advance(state.body, input)?;
        let returned = body.feet().world()[1] < self.scene.return_y;
        if returned {
            body = self.spawn;
        }
        let mut centre = body.feet().world();
        centre[1] += METRE;
        let mut lit = state.lit;
        let mut collected = vec![];
        for b in &self.scene.beacons {
            let bit = 1 << (b.id - 1);
            if lit & bit == 0 && within(centre, b.at) {
                lit |= bit;
                collected.push(b.id);
            }
        }
        Ok((
            State { tick, body, lit },
            Events {
                contacts,
                returned,
                collected,
            },
        ))
    }
}

fn within(centre: Point, beacon: Point) -> bool {
    let mut remaining = METRE * METRE;
    for i in 0..3 {
        let d = (centre[i] - beacon[i]).abs();
        if d > METRE {
            return false;
        }
        remaining -= d * d;
    }
    remaining >= 0
}
