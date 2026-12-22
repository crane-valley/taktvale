//! A new project contains editable inputs only. It shares the installed player.
use super::{Scene, publish};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_action::crossing::{FROSTBANK, Mission, schema::schema};

pub fn create(root: &Path) -> Result<Value> {
    let scene = include_str!("../frostbank.json");
    let camera = Scene::read(scene.as_bytes())?;
    let guide = Mission::read(FROSTBANK.as_bytes())?;
    let sample = guide.audit()?;
    ensure!(sample["success"] == true, "Starter guide failed its audit");
    let shape = serde_json::to_vec_pretty(&schema())?;
    let files = [
        ("plan.json", FROSTBANK.as_bytes()),
        ("scene.json", scene.as_bytes()),
        ("plan.schema.json", shape.as_slice()),
        ("README.md", include_bytes!("../PROJECT.md").as_slice()),
    ];
    fs::create_dir(root).context("Choose a new directory under an existing parent")?;
    for (name, bytes) in files {
        publish(&root.join(name), bytes).with_context(|| {
            format!("Project incomplete while writing {name}. Check the new folder.")
        })?;
    }
    Ok(
        json!({"version":1,"project":root,"files":files.map(|(name,_)|name),
    "plan_sha256":sample["plan_sha256"],"trace_sha256":sample["trace_sha256"],
    "ticks":guide.ticks(),"turns_per_second":camera.turns_per_second}),
    )
}
