//! Keep the editor inputs separate from the resolved guide and its replay.
use super::{Scene, Take, Weather};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use taktvale_action::frontier::{self, Mission, compose, crew::Recording, world::WorldJournal};

const DESCRIPTOR: &str = "project.json";
const MISSION: &str = "mission.json";
const CUES: &str = "cues.json";
const SCENE: &str = "scene.json";
const WIND: &str = "wind.json";
const FILES: [(&str, usize, &[u8]); 5] = [
    (
        DESCRIPTOR,
        4096,
        include_bytes!("../../examples/cinder-bend/project.json"),
    ),
    (
        MISSION,
        frontier::MAX_BYTES,
        include_bytes!("../../examples/cinder-bend/mission.json"),
    ),
    (
        CUES,
        compose::MAX_BYTES,
        include_bytes!("../../examples/cinder-bend/cues.json"),
    ),
    (
        SCENE,
        16384,
        include_bytes!("../../examples/cinder-bend/scene.json"),
    ),
    (
        WIND,
        4096,
        include_bytes!("../../examples/cinder-bend/wind.json"),
    ),
];

pub type Files = BTreeMap<&'static str, Vec<u8>>;

pub fn example() -> Files {
    FILES
        .into_iter()
        .map(|(key, _, data)| (key, data.to_vec()))
        .collect()
}

pub fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "Expected a regular file"
    );
    let mut data = Vec::new();
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= max, "File exceeds {max} bytes");
    Ok(data)
}

pub fn load(dir: &Path) -> Result<Files> {
    FILES
        .into_iter()
        .map(|(name, limit, _)| Ok((name, read(&dir.join(name), limit).context(name)?)))
        .collect()
}

pub fn publish(dir: &Path, files: &Files) -> Result<()> {
    fs::create_dir(dir).context("Choose a new output directory")?;
    // Publish the receipt last so interrupted copies fail verification.
    for (name, data) in files
        .iter()
        .filter(|(name, _)| **name != "report.json")
        .chain(files.get_key_value("report.json"))
    {
        let mut file = File::create_new(dir.join(name)).context(*name)?;
        file.write_all(data).context(*name)?;
        file.flush().context(*name)?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    region: [i32; 3],
    local: [u32; 3],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goals {
    pub finish_by: u32,
    pub min_hero_hp: u16,
    pub shots: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u8,
    title: String,
    anchor: Anchor,
    first_tick: String,
    goals: Goals,
}

pub struct Expedition {
    pub title: String,
    pub goals: Goals,
    pub take: Take,
    pub scene: Scene,
    pub weather: Weather,
    pub cues: Vec<compose::ResolvedCue>,
    pub hp: [u16; 4],
    pub camp: frontier::Camp,
}

#[derive(Debug)]
pub struct Problem(pub Value);

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let issue = &self.0;
        write!(
            f,
            "{}{}: {}",
            issue["file"].as_str().unwrap_or(MISSION),
            issue["pointer"].as_str().unwrap_or(""),
            issue["code"].as_str().unwrap_or("invalid")
        )
    }
}
impl std::error::Error for Problem {}

impl From<compose::Problem> for Problem {
    fn from(error: compose::Problem) -> Self {
        let mut issue = json!(&error);
        issue["file"] = if error.cue.is_some() || error.code.starts_with("cue_") {
            json!(CUES)
        } else {
            json!(MISSION)
        };
        if let Some(i) = error.cue {
            issue["pointer"] = json!(format!("/cues/{i}"));
        }
        Self(issue)
    }
}

fn read_mission(data: &[u8]) -> Result<Mission> {
    let code = match Mission::read(data) {
        Ok(mission) => return Ok(mission),
        Err(code) => code,
    };
    let mut issue = json!({"file":MISSION,"code":code});
    if code == "unknown_site" {
        let mission: Mission = serde_json::from_slice(data).context(MISSION)?;
        for (slot, route) in mission.routes.iter().enumerate() {
            if let Some(step) = route.iter().position(|id| mission.land.index(id).is_none()) {
                issue["pointer"] = json!(format!("/routes/{slot}/{step}"));
                issue["available"] =
                    json!(mission.land.sites.iter().map(|s| &s.id).collect::<Vec<_>>());
                break;
            }
        }
    }
    if code == "invalid_mission" {
        named::<Mission>(data).context(MISSION)?;
    }
    Err(Problem(issue).into())
}

fn named<T: serde::de::DeserializeOwned + Serialize>(data: &[u8]) -> Result<T> {
    let v: T = serde_json::from_slice(data)?;
    ensure!(
        serde_json::from_slice::<Value>(data)? == json!(&v),
        "Expected named fields"
    );
    Ok(v)
}

pub fn compile(files: &Files) -> Result<Expedition> {
    let project: Project = named(&files[DESCRIPTOR]).context(DESCRIPTOR)?;
    ensure!(
        project.version == 1
            && (1..=80).contains(&project.title.chars().count())
            && !project.title.trim().is_empty()
            && !project.title.chars().any(char::is_control),
        "project.json requires version 1 and a one-line title of 1 to 80 characters"
    );
    let scene = Scene::read(&files[SCENE]).context(SCENE)?;
    ensure!(scene.expedition, "scene.json must cover the expedition");
    let weather: Weather = serde_json::from_slice(&files[WIND]).context(WIND)?;
    weather.validate().context(WIND)?;
    let mission = read_mission(&files[MISSION])?;
    taktvale_bellback::journey::extents(&mission).context(MISSION)?;
    let sheet: compose::Sheet = named(&files[CUES]).context(CUES)?;
    let goals = &project.goals;
    let mut names = BTreeSet::new();
    ensure!(
        (1..=frontier::MAX_TICKS).contains(&goals.finish_by)
            && goals.min_hero_hp <= 100
            && goals
                .shots
                .iter()
                .all(|id| names.insert(id) && scene.shots.iter().any(|shot| shot.id == *id)),
        "Check project.json goals, including shot names against scene.json"
    );
    let trial = compose::compose(mission, &sheet).map_err(Problem::from)?;
    let placed = WorldJournal::place(&serde_json::to_vec(&json!({
        "anchor":project.anchor, "first_tick":project.first_tick, "expedition":trial.save
    }))?)
    .map_err(|code| Problem(json!({"file":DESCRIPTOR,"code":code})))?;
    let hp = placed.game().hunt().state().members.map(|hero| hero.hp);
    let camp = placed.game().state().camp;
    let save = placed.save().map_err(anyhow::Error::msg)?;
    let take = Take::from_recording(Recording::Placed(save), true)?;
    Ok(Expedition {
        title: project.title,
        goals: project.goals,
        take,
        scene,
        weather,
        cues: trial.resolved,
        hp,
        camp,
    })
}
