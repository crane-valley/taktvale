//! Projects are data. Only explicit export operations create files.
use crate::{
    director::{Anchors, Plan, Shot},
    math::{V, metres},
    play::Play,
    route_bench,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use taktvale_action::{
    room3::{self, Beacon, Leg, Room},
    space3::{METRE, Point, Solid},
};

pub const MAX_FILE: u64 = 131072;
pub const MAX_PROPS: usize = 32;
pub const RANGE: i64 = 96 * METRE;

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Garden {
    Lotus,
    Tor,
}
impl Garden {
    pub fn name(self) -> &'static str {
        match self {
            Self::Lotus => "Lotus Crossing",
            Self::Tor => "Lantern Tor",
        }
    }
    pub fn base(self) -> Room {
        let text = match self {
            Self::Lotus => include_str!("../../../scenes/lotus.json"),
            Self::Tor => room3::SAMPLE,
        };
        Room::read(text.as_bytes()).unwrap()
    }
    fn focus(self) -> V {
        match self {
            Self::Lotus => V(0., 1., 0.),
            Self::Tor => V(0., 0.7, 0.),
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Time {
    Day,
    Dusk,
    Night,
}
impl Time {
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Dusk => "Dusk",
            Self::Night => "Night",
        }
    }
    #[cfg(feature = "studio-ui")]
    pub fn next(self) -> Self {
        match self {
            Self::Day => Self::Dusk,
            Self::Dusk => Self::Night,
            Self::Night => Self::Day,
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Amber,
    Jade,
    Rose,
    Stone,
}
impl Kind {
    #[cfg(feature = "studio-ui")]
    pub fn name(self) -> &'static str {
        match self {
            Self::Amber => "Amber",
            Self::Jade => "Jade",
            Self::Rose => "Rose",
            Self::Stone => "Step",
        }
    }
    #[cfg(feature = "studio-ui")]
    pub fn next(self) -> Self {
        match self {
            Self::Amber => Self::Jade,
            Self::Jade => Self::Rose,
            Self::Rose => Self::Stone,
            Self::Stone => Self::Amber,
        }
    }
    pub fn colour(self) -> u32 {
        match self {
            Self::Amber => 0xffbc52,
            Self::Jade => 0x52efc6,
            Self::Rose => 0xff6980,
            Self::Stone => 0xc3bc9e,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    pub id: u8,
    pub kind: Kind,
    pub at: Point,
}
impl Prop {
    pub fn solid(self) -> Option<Solid> {
        let [x, y, z] = self.at;
        (self.kind == Kind::Stone).then(|| Solid {
            id: 1000 + u32::from(self.id),
            min: [x - METRE, y - METRE / 2, z - METRE],
            max: [x + METRE, y, z + METRE],
        })
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub version: u8,
    pub garden: Garden,
    pub light: Time,
    pub tick: u32,
    pub camera: String,
    pub cameras: Plan,
    pub beacons: Vec<Beacon>,
    pub route: Vec<Leg>,
    pub props: Vec<Prop>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Seek { tick: u32 },
    Light { light: Time },
    Activate { name: String },
    Camera { shot: Shot },
    RemoveCamera { name: String },
    Beacon { beacon: Beacon },
    RemoveBeacon { id: u8 },
    Prop { prop: Prop },
    RemoveProp { id: u8 },
    Leg { index: usize, leg: Leg },
    Route { legs: Vec<Leg> },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub version: u8,
    pub base: String,
    pub edits: Vec<Edit>,
}

pub fn take<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let mut data = vec![];
    File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_FILE,
        "Studio input exceeds 128 KiB"
    );
    Ok(serde_json::from_slice(&data)?)
}
pub fn put(path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    ensure!((bytes.len() as u64) < MAX_FILE, "Export exceeds 128 KiB");
    let mut f = File::create_new(path).context("Provide a new file")?;
    f.write_all(&bytes)?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    Ok(())
}
fn upsert<T>(items: &mut Vec<T>, item: T, find: impl Fn(&T, &T) -> bool) {
    if let Some(old) = items.iter_mut().find(|v| find(v, &item)) {
        *old = item;
    } else {
        items.push(item);
    }
}
fn remove<T>(items: &mut Vec<T>, find: impl Fn(&T) -> bool) -> Result<()> {
    let i = items.iter().position(find).context("Unknown item")?;
    items.remove(i);
    Ok(())
}
impl Edit {
    pub fn apply(self, p: &mut Project) -> Result<()> {
        match self {
            Self::Seek { tick } => p.tick = tick,
            Self::Light { light } => p.light = light,
            Self::Activate { name } => p.camera = name,
            Self::Camera { shot } => upsert(&mut p.cameras.shots, shot, |a, b| a.name == b.name),
            Self::RemoveCamera { name } => remove(&mut p.cameras.shots, |s| s.name == name)?,
            Self::Beacon { beacon } => upsert(&mut p.beacons, beacon, |a, b| a.id == b.id),
            Self::RemoveBeacon { id } => remove(&mut p.beacons, |b| b.id == id)?,
            Self::Prop { prop } => upsert(&mut p.props, prop, |a, b| a.id == b.id),
            Self::RemoveProp { id } => remove(&mut p.props, |b| b.id == id)?,
            Self::Leg { index, leg } => *p.route.get_mut(index).context("Unknown leg")? = leg,
            Self::Route { legs } => p.route = legs,
        }
        Ok(())
    }
}
impl Project {
    pub fn example(garden: Garden) -> Result<Self> {
        let base = garden.base();
        let (tick, text) = match garden {
            Garden::Lotus => (112, include_str!("../../../cameras/lotus.json")),
            Garden::Tor => (152, include_str!("../../../cameras/tor.json")),
        };
        let cameras: Plan = serde_json::from_str(text)?;
        Ok(Self {
            version: 1,
            garden,
            light: Time::Dusk,
            tick,
            camera: cameras.shots[0].name.clone(),
            cameras,
            beacons: base.scene().beacons.clone(),
            route: base.scene().route.clone(),
            props: vec![],
        })
    }
    pub fn id(&self) -> String {
        format!("{:x}", Sha256::digest(serde_json::to_vec(self).unwrap()))
    }
    pub fn shot(&self) -> Result<&Shot> {
        self.cameras
            .shots
            .iter()
            .find(|s| s.name == self.camera)
            .context("Select an existing camera")
    }
    pub fn room(&self) -> Result<Room> {
        ensure!(self.version == 1, "Expected studio version 1");
        self.cameras.clone().checked()?;
        self.shot()?;
        let mut scene = self.garden.base().scene().clone();
        scene.route = self.route.clone();
        scene.beacons = self.beacons.clone();
        let mut ids = BTreeSet::new();
        ensure!(self.props.len() <= MAX_PROPS, "At most 32 props");
        let local = |a: Point| a.iter().all(|v| (-RANGE..=RANGE).contains(v));
        ensure!(
            self.beacons.iter().all(|b| local(b.at)),
            "Beacon outside studio range"
        );
        ensure!(
            self.props.iter().filter(|p| p.kind != Kind::Stone).count() + self.beacons.len() <= 16,
            "At most 16 lamps and beacons combined"
        );
        for prop in &self.props {
            ensure!(
                prop.id != 0 && ids.insert(prop.id) && local(prop.at),
                "Invalid or duplicate prop"
            );
            if let Some(step) = prop.solid() {
                scene.solids.push(step);
            }
        }
        let room = Room::new(scene)?;
        ensure!(
            (self.tick as usize) < room.inputs().len(),
            "Seek inside the edited route"
        );
        Ok(room)
    }
    pub fn anchors(&self, at: Point) -> Anchors {
        Anchors::from([
            ("origin".into(), V::default()),
            ("focus".into(), self.garden.focus()),
            ("traveller".into(), metres(at, [0; 3])),
        ])
    }
}

pub struct Timeline {
    pub room: Room,
    pub positions: Vec<Point>,
    pub pickups: Vec<(u8, u32)>,
    pub returns: Vec<u32>,
    pub jumps: Vec<u32>,
    pub digest: String,
    pub complete: bool,
}

impl Timeline {
    fn build(room: Room) -> Result<Self> {
        let mut play = Play::new(&room);
        let mut trace = route_bench::initial(&play)?;
        let mut positions = Vec::with_capacity(room.inputs().len());
        let (mut pickups, mut returns, mut jumps) = (vec![], vec![], vec![]);
        for (i, &input) in room.inputs().iter().enumerate() {
            let tick = i as u32;
            if input.jump {
                jumps.push(tick);
            }
            play.step(&room, input)?;
            route_bench::append(&mut trace, &play)?;
            let e = play.events().unwrap();
            if e.returned {
                returns.push(tick);
            }
            pickups.extend(e.collected.iter().map(|&id| (id, tick)));
            positions.push(play.state().body.feet().world());
        }
        let complete = room.complete(play.state());
        Ok(Self {
            room,
            positions,
            digest: format!("{:x}", trace.finalize()),
            pickups,
            returns,
            jumps,
            complete,
        })
    }
    pub fn last(&self) -> u32 {
        self.positions.len() as u32 - 1
    }
    pub fn verify(&self, p: &Project) -> Result<()> {
        for shot in &p.cameras.shots {
            let a = p.anchors(self.positions[p.tick as usize]);
            shot.lens(&a)?;
            if shot.eye.anchor != shot.target.anchor {
                for &at in &self.positions {
                    shot.lens(&p.anchors(at))
                        .with_context(|| format!("Camera {} crosses its target", shot.name))?;
                }
            }
        }
        Ok(())
    }
}

pub struct Session {
    pub project: Project,
    pub track: Timeline,
    pub play: Play,
}

impl Session {
    pub fn new(project: Project) -> Result<Self> {
        let track = Timeline::build(project.room()?)?;
        track.verify(&project)?;
        let play = Play::sample(&track.room, project.tick)?;
        Ok(Self {
            project,
            track,
            play,
        })
    }
    pub fn replace(&mut self, p: Project) -> Result<()> {
        let room = p.room()?;
        if room.scene() != self.track.room.scene() {
            *self = Self::new(p)?;
        } else {
            if p.cameras != self.project.cameras {
                self.track.verify(&p)?;
            }
            self.seek(p.tick)?;
            self.project = p;
        }
        Ok(())
    }
    pub fn apply(&mut self, edits: impl IntoIterator<Item = Edit>) -> Result<()> {
        let mut p = self.project.clone();
        for edit in edits {
            edit.apply(&mut p)?;
        }
        self.replace(p)
    }
    pub fn patch(&mut self, patch: Patch) -> Result<()> {
        ensure!(
            patch.version == 1 && (1..=64).contains(&patch.edits.len()),
            "Expected one to 64 edits at version 1"
        );
        ensure!(
            self.project.id() == patch.base,
            "The project changed. Inspect before applying"
        );
        self.apply(patch.edits)
    }
    pub fn seek(&mut self, tick: u32) -> Result<()> {
        ensure!(tick <= self.track.last(), "Tick outside route");
        if tick != self.project.tick {
            if tick == self.project.tick + 1 {
                self.play
                    .step(&self.track.room, self.track.room.inputs()[tick as usize])?;
            } else {
                self.play = Play::sample(&self.track.room, tick)?;
            }
            self.project.tick = tick;
        }
        Ok(())
    }
    pub fn view(&self) -> Result<crate::math::Lens> {
        self.project
            .shot()?
            .lens(&self.project.anchors(self.play.state().body.feet().world()))
    }
    pub fn report(&self) -> Value {
        let t = &self.track;
        json!({"version":1,"revision":self.project.id(),"layout":t.room.layout_id(),"trajectory":t.digest,
            "garden":self.project.garden,"camera":self.project.camera,"light":self.project.light,
            "frame":self.play.record(),"count":t.positions.len(),"complete":t.complete,
            "jumps":t.jumps,"returns":t.returns,"pickups":t.pickups,
            "lamps":self.project.props.iter().filter(|p|p.kind!=Kind::Stone).count(),
            "solids":t.room.space().solids().len()})
    }
    pub fn export(&self, path: &Path) -> Result<()> {
        ensure!(
            serde_json::to_vec_pretty(self.track.room.scene())?.len() < room3::MAX_BYTES,
            "Room exceeds the headless input limit"
        );
        fs::create_dir(path).context("Provide a new output directory")?;
        put(&path.join("project.json"), &self.project)?;
        put(&path.join("cameras.json"), &self.project.cameras)?;
        put(&path.join("room.json"), self.track.room.scene())?;
        put(&path.join("report.json"), &self.report())?;
        Ok(())
    }
}
