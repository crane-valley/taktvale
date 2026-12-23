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
        let content = book.project_files().filter(|(name, _)| name != PROJECT);
        let mut names = Vec::new();
        let input = content.map(|(name, bytes)| {
            names.push(name.clone());
            Ok((name, bytes))
        });
        let missions = files::maps(input, &scene.landmarks)?;
        let maps = names
            .into_iter()
            .zip(missions)
            .map(|(file, m)| {
                let ids = scene
                    .landmarks
                    .iter()
                    .filter(|item| item.land_seed == m.land.seed)
                    .map(|item| item.id.as_str())
                    .collect::<Vec<_>>();
                json!({"file":file,"land_seed":m.land.seed,"landmarks":ids})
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

pub(super) fn run(op: &str, dir: &Path) -> Result<Value> {
    if op == "new" {
        fs::create_dir(dir).context("Choose a new folder for the campaign sources")?;
        files::write(
            dir,
            CLIP,
            include_bytes!("../../examples/low-tide/first-flame.json"),
        )?;
        files::write(
            dir,
            SCENE,
            include_bytes!("../../examples/low-tide/scene.json"),
        )?;
        files::write(
            dir,
            PROJECT,
            include_bytes!("../../examples/low-tide/campaign.json"),
        )?;
        return Ok(json!({"version":1,"ok":true,"campaign":PROJECT,"scene":SCENE,"clip":CLIP}));
    }
    Draft::read(dir)?.survey()
}

pub(crate) fn open(dir: &Path, route: &str) -> Result<(Take, Scene, Value)> {
    ensure!(
        route.len() <= MAX_CHAPTERS * 25,
        "Choose a bounded route of up to {MAX_CHAPTERS} chapter IDs"
    );
    let draft = Draft::read(dir)?;
    let mut trial = Progress::new(&draft.book)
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
    let mut info = draft.identity;
    info["route"] = json!(route);
    info["chapter"] = json!(leg.chapter);
    let take = Take::from_recording(Recording::Placed(leg.save), true)?;
    Ok((take, draft.scene, info))
}
