//! Carry a replay, placement and presentation with a partitioned checkpoint.
use crate::{Scene, Source, fresh, input, publish};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use taktvale_action::crossing::{
    Live, MAX_TAKE_BYTES, Take,
    ownership::{MAX_CONFIG, Operation, PLACEMENT, Schedule, Trial, watch},
};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Save {
    pub boundary: u32,
    pub dir: PathBuf,
    pub placement: Option<Vec<u8>>,
    pub metres: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    version: u16,
    storage_metres: u8,
}

struct World {
    dir: PathBuf,
    layout: Layout,
    placement: Vec<u8>,
    recording: Vec<u8>,
    trial: Trial,
}

pub(super) struct Loaded {
    pub take: Take,
    pub placement: Vec<u8>,
    metres: u8,
    report: Value,
}

fn check(path: &Path, directory: bool) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Unexpected reparse point"
        );
    }
    ensure!(
        if directory {
            meta.is_dir()
        } else {
            meta.is_file()
        },
        "Expected a private world directory with regular files"
    );
    Ok(())
}

fn read(dir: &Path, name: &str, max: usize) -> Result<Vec<u8>> {
    let path = dir.join(name);
    check(&path, false)?;
    input(path, max)
}

pub(super) fn outside(dir: &Path, dest: &Path) -> Result<()> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    ensure!(
        !parent.canonicalize()?.starts_with(dir.canonicalize()?),
        "Choose an output outside the source world"
    );
    Ok(())
}

pub(super) fn scene(dir: &Path) -> Result<Scene> {
    Scene::read(&read(dir, "scene.json", 16384)?)
}

fn layout(dir: &Path) -> Result<Layout> {
    check(dir, true)?;
    let bytes = read(dir, "world.json", 1024)?;
    let layout: Layout = serde_json::from_slice(&bytes)?;
    ensure!(
        layout.version == 1 && serde_json::from_slice::<Value>(&bytes)? == json!(layout),
        "Invalid world settings"
    );
    Ok(layout)
}

impl Save {
    pub fn run(self, source: Source, scene: Scene) -> Result<Value> {
        let recording = match source {
            Source::Plan(plan) => {
                let mut guide = Live::new(&plan)?;
                guide.guide_to(plan.ticks())?;
                guide.capture()?
            }
            Source::Recording(take) => take.resume()?.capture()?,
        };
        World::new(
            &self.dir,
            self.metres,
            self.placement.unwrap_or_else(|| PLACEMENT.to_vec()),
            serde_json::to_vec(&recording)?,
        )?
        .write(self.boundary, scene)
    }
}

impl World {
    fn new(dir: &Path, metres: u8, placement: Vec<u8>, recording: Vec<u8>) -> Result<Self> {
        ensure!(
            metres.is_power_of_two() && metres <= 64,
            "Storage width must be a power of two from 1 to 64 metres"
        );
        let trial = Trial::from_take(Take::read(&recording)?, &placement)?;
        Ok(Self {
            dir: dir.into(),
            layout: Layout {
                version: 1,
                storage_metres: metres,
            },
            placement,
            recording,
            trial,
        })
    }

    fn load(dir: &Path) -> Result<Self> {
        let layout = layout(dir)?;
        Self::new(
            dir,
            layout.storage_metres,
            read(dir, "placement.json", MAX_CONFIG)?,
            read(dir, "recording.json", MAX_TAKE_BYTES)?,
        )
    }

    fn run(&self, op: Operation<'_>) -> Result<Value> {
        Ok(self
            .trial
            .partitioned(op, Schedule::default(), self.layout.storage_metres)?)
    }

    fn write(self, boundary: u32, scene: Scene) -> Result<Value> {
        ensure!(
            boundary <= self.trial.available(),
            "Save goes past the recording"
        );
        let settings = serde_json::to_vec_pretty(&self.layout)?;
        let image = serde_json::to_vec_pretty(&scene)?;
        Scene::read(&image)?;
        fs::create_dir(&self.dir)?;
        publish(&self.dir.join("placement.json"), &self.placement)?;
        publish(&self.dir.join("recording.json"), &self.recording)?;
        publish(&self.dir.join("scene.json"), &image)?;
        let result = self.run(Operation::Create {
            dir: &self.dir.join("state"),
            stop: boundary,
        })?;
        publish(&self.dir.join("world.json"), &settings)?;
        Ok(result)
    }

    fn inspect(&self) -> Result<Value> {
        self.run(Operation::Inspect(&self.dir.join("state")))
    }
}

pub(super) fn open(dir: &Path) -> Result<Loaded> {
    let world = World::load(dir)?;
    let report = world.inspect()?;
    let boundary = serde_json::from_value(report["state"]["boundary"].clone())?;
    let full = Take::read(&world.recording)?;
    let live = full.at(boundary)?;
    ensure!(
        live.summary()? == report["state"]["crossing"],
        "Checkpoint and replay disagree"
    );
    let take = Take::read(&serde_json::to_vec(&live.capture()?)?)?;
    Ok(Loaded {
        take,
        placement: world.placement,
        metres: world.layout.storage_metres,
        report,
    })
}

fn fork(dir: &Path, tip: &str, file: &Path, dest: &Path) -> Result<Value> {
    outside(dir, dest)?;
    let saved = open(dir)?;
    ensure!(
        saved.report["state"]["tip"] == tip,
        "Parent checkpoint changed"
    );
    let bytes = input(file, MAX_TAKE_BYTES)?;
    let next = Take::read(&bytes)?;
    ensure!(
        next.mission().identity() == saved.take.mission().identity()
            && next.ticks() > saved.take.ticks()
            && next.inputs().starts_with(saved.take.inputs()),
        "Expected a longer recording with the same mission and accepted prefix"
    );
    let scene = scene(dir)?;
    scene.camera.validate_target(next.mission())?;
    let mut result =
        World::new(dest, saved.metres, saved.placement, bytes)?.write(next.ticks(), scene)?;
    result["forked_from"] = saved.report["storage"].clone();
    Ok(result)
}

pub(super) fn command(op: &str, args: &[String]) -> Result<Value> {
    match (op, args) {
        ("inspect", [dir]) => World::load(Path::new(dir))?.inspect(),
        ("advance", [tip, stop, dir]) => {
            let root = Path::new(dir);
            World::load(root)?.run(Operation::Advance {
                dir: &root.join("state"),
                tip,
                stop: stop.parse()?,
            })
        }
        ("watch", [dir, index, id, width, radius]) => {
            let root = Path::new(dir);
            let layout = layout(root)?;
            let result = watch(
                &root.join("state"),
                index,
                id.parse()?,
                width.parse()?,
                radius.parse()?,
            )?;
            ensure!(
                result["storage_metres"] == layout.storage_metres,
                "Storage width changed"
            );
            Ok(result)
        }
        ("export", [dir, file]) => {
            let root = Path::new(dir);
            let dest = Path::new(file);
            outside(root, dest)?;
            fresh(dest, "json")?;
            let loaded = open(root)?;
            let data = serde_json::to_vec(&loaded.take.resume()?.capture()?)?;
            publish(dest, &data).context("Could not export a new take")?;
            Ok(
                json!({"version":1,"ok":true,"saved":file,"bytes":data.len(),
                "storage":loaded.report["storage"]}),
            )
        }
        ("fork", [tip, dir, file, dest]) => {
            fork(Path::new(dir), tip, Path::new(file), Path::new(dest))
        }
        _ => bail!(
            "Use world save, inspect, advance, watch, export or fork with the documented arguments"
        ),
    }
}
