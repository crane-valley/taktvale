//! Rehearse a directly editable campaign without publishing a campaign directory.
use super::{Book, MAX_CHAPTERS, Progress, Recording, Scene, Take, files};
use crate::digest;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_action::frontier::campaign::MAX_PROJECT_BYTES;

const PROJECT: &str = "campaign.json";
const SCENE: &str = "scene.json";
const CLIP: &str = "first-flame.json";

struct Draft {
    book: Book,
    scene: Scene,
    identity: Value,
    maps: Vec<Value>,
}

impl Draft {
    fn read(dir: &Path) -> Result<Self> {
        let project = files::read(&dir.join(PROJECT), MAX_PROJECT_BYTES)?;
        let book = Book::read_project(&project)
            .context("Expected a single campaign project in campaign.json")?;
        let data = files::read(&dir.join(SCENE), 16384)?;
        let scene = Scene::read(&data).context("Read scene.json")?;
        ensure!(scene.expedition, "Expected an expedition scene");
        files::validate(&book, &scene.landmarks)?;
        let maps = book
            .definition()
            .chapters
            .iter()
            .zip(book.templates())
            .map(|(c, m)| {
                let file = format!("mission-{}.json", c.id);
                let ids = scene
                    .landmarks
                    .iter()
                    .filter(|item| item.land_seed == m.land.seed)
                    .map(|item| item.id.as_str())
                    .collect::<Vec<_>>();
                let mut map = json!({"file":file,"land_seed":m.land.seed,"landmarks":ids});
                if let Some(plan) = &m.boss.phases {
                    map["phases"] = json!(plan);
                }
                map
            })
            .collect();
        let identity = json!({"book":book.id(),"campaign_sha256":digest(&project),"scene_sha256":digest(&data)});
        Ok(Self {
            book,
            scene,
            identity,
            maps,
        })
    }

    fn survey(&self) -> Result<Value> {
        let mut result = Progress::new(&self.book)
            .check()
            .map_err(anyhow::Error::msg)?;
        result["draft"] = self.identity.clone();
        result["maps"] = json!(self.maps);
        result["shots"] = json!(
            self.scene
                .shots
                .iter()
                .map(|shot| shot.id.as_str())
                .collect::<Vec<_>>()
        );
        Ok(result)
    }
}

const BASE_PROJECT: &[u8] = include_bytes!("../../examples/low-tide/campaign.json");
const BASE_SCENE: &[u8] = include_bytes!("../../examples/low-tide/scene.json");

fn high_water() -> Result<[Vec<u8>; 3]> {
    let variation: Value =
        serde_json::from_slice(include_bytes!("../../examples/low-tide/high-water.json"))?;
    let mut project: Value = serde_json::from_slice(BASE_PROJECT)?;
    let mut scene: Value = serde_json::from_slice(BASE_SCENE)?;
    let chapter = project["missions"]
        .as_array_mut()
        .context("Missing missions")?
        .iter_mut()
        .find(|row| row["chapter"] == variation["chapter"])
        .context("Missing High Water chapter")?;
    chapter["mission"]["rules"] = json!(3);
    chapter["mission"]["boss"]["phases"] = variation["phases"].clone();
    scene["indicators"] = variation["indicators"].clone();
    let shots = scene["shots"]
        .as_array_mut()
        .context("Missing scene shots")?;
    shots.retain(|s| s["id"] != "signal" && s["id"] != "gate");
    shots.extend_from_slice(
        variation["shots"]
            .as_array()
            .context("Missing phase shots")?,
    );
    let encode = |value: &Value| -> Result<Vec<u8>> {
        let mut bytes = serde_json::to_vec_pretty(value)?;
        bytes.push(b'\n');
        Ok(bytes)
    };
    Ok([
        encode(&project)?,
        encode(&scene)?,
        encode(&variation["clip"])?,
    ])
}

pub(super) fn run(op: &str, dir: &Path, phases: bool) -> Result<Value> {
    if op != "new" {
        return Draft::read(dir)?.survey();
    }
    let variant = phases.then(high_water).transpose()?;
    let (campaign, scene, clip, recipe): (&[u8], &[u8], &str, &[u8]) = match &variant {
        Some([campaign, scene, clip]) => (campaign, scene, "rising-water.json", clip),
        None => (
            BASE_PROJECT,
            BASE_SCENE,
            CLIP,
            include_bytes!("../../examples/low-tide/first-flame.json"),
        ),
    };
    fs::create_dir(dir).context("Choose a new folder for the campaign sources")?;
    files::write(dir, clip, recipe)?;
    files::write(dir, SCENE, scene)?;
    files::write(dir, PROJECT, campaign)?;
    Ok(json!({"version":1,"ok":true,"campaign":PROJECT,"scene":SCENE,"clip":clip}))
}

pub(crate) fn open(dir: &Path, route: &str) -> Result<(Take, Scene, Value)> {
    let draft = Draft::read(dir)?;
    rehearse(draft.book, draft.scene, draft.identity, route)
}

pub(crate) fn product(
    file: &Path,
    id: &str,
    scene: &Path,
    route: &str,
) -> Result<(Take, Scene, Value)> {
    let data = files::read(scene, 16384)?;
    let scene = Scene::read(&data)?;
    ensure!(scene.expedition, "Expected an expedition scene");
    let book = files::product(file, id, &scene.landmarks)?;
    let info = json!({"book":book.id(),"file_blake3_256":id,"scene_sha256":digest(&data)});
    rehearse(book, scene, info, route)
}

pub(super) fn rehearse(
    book: Book,
    scene: Scene,
    mut info: Value,
    route: &str,
) -> Result<(Take, Scene, Value)> {
    ensure!(
        route.len() <= MAX_CHAPTERS * 25,
        "Choose a bounded route of up to {MAX_CHAPTERS} chapter IDs"
    );
    let mut trial = Progress::new(&book)
        .rehearse(route)
        .map_err(anyhow::Error::msg)?;
    // A failed attempt is useful footage. Never show it as the next chapter.
    let count = trial.legs.len();
    let leg = trial.legs.pop().context("Missing chapter")?;
    ensure!(
        route.split(',').count() == count,
        "Route stopped at {} before the requested chapter",
        leg.chapter
    );
    info["route"] = json!(route);
    info["chapter"] = json!(leg.chapter);
    let take = Take::from_recording(Recording::Placed(leg.save), true)?;
    Ok((take, scene, info))
}
