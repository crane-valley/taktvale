//! A new project contains editable inputs only. It shares the installed player.
use super::{Scene, acting, fresh, input, publish};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_action::crossing::{
    CEDAR, FROSTBANK, MAX_BYTES, Mission, compose,
    schema::{brief_schema, schema},
};

pub fn compose(command: &str, args: &[String]) -> Result<Value> {
    match (command, args) {
        ("brief-schema", []) => Ok(brief_schema()),
        ("brief", []) => Ok(compose::example()?),
        ("brief", [file]) => {
            let path = Path::new(file);
            fresh(path, "json")?;
            let data = compose::example()?;
            publish(path, &serde_json::to_vec_pretty(&data)?)?;
            Ok(
                json!({"version":1,"saved":file,"stages":data["stages"].as_array().map_or(0,Vec::len)}),
            )
        }
        ("compose", [file, extra @ ..]) => {
            let out = match extra {
                [] => None,
                [flag, name] if flag == "--out" => {
                    let path = Path::new(name);
                    fresh(path, "json")?;
                    Some(path)
                }
                _ => bail!("Use compose BRIEF.json [--out NEW.json]"),
            };
            let mut report = compose::compile(&input(file, compose::MAX_BRIEF)?)?;
            if let Some(path) = out {
                let bytes = plan_bytes(&report["crossing"])?;
                publish(path, &bytes)?;
                report["saved"] = json!(path);
            }
            Ok(report)
        }
        _ => bail!("Use brief [NEW.json], brief-schema or compose BRIEF.json [--out NEW.json]"),
    }
}

pub(super) fn plan_bytes(plan: &Value) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec_pretty(plan)?;
    Ok(if bytes.len() > MAX_BYTES {
        serde_json::to_vec(plan)?
    } else {
        bytes
    })
}

type Files = Vec<(&'static str, Vec<u8>)>;

fn watch(files: &mut Files) -> Result<Vec<u8>> {
    let mut brief = compose::example()?;
    let gather = brief["stages"]
        .as_array_mut()
        .and_then(|steps| {
            steps
                .iter_mut()
                .find(|stage| stage["name"] == "Gather by the hearth")
        })
        .context("Missing hearth assignment")?;
    gather["tasks"] = serde_json::from_str(include_str!("../watch/marks.json"))?;
    let tasks = serde_json::to_vec_pretty(&brief)?;
    let report = compose::compile(&tasks)?;
    ensure!(report["success"] == true, "Could not stage the watch");
    let plan = plan_bytes(&report["crossing"])?;
    let cues = include_bytes!("../watch/acting.json");
    acting::Acting::read(cues, &Mission::read(&plan)?)?;
    let mut portrait: Value = serde_json::from_str(include_str!("../watch/scene.json"))?;
    portrait["camera"] = serde_json::from_str(include_str!("../watch/portrait.json"))?;
    let portrait = serde_json::to_vec_pretty(&portrait)?;
    Scene::read(&portrait)?;
    files.extend([
        ("tasks.json", tasks),
        (
            "tasks.schema.json",
            serde_json::to_vec_pretty(&brief_schema())?,
        ),
        ("acting.json", cues.to_vec()),
        (
            "acting.schema.json",
            serde_json::to_vec_pretty(&acting::schema())?,
        ),
        ("portrait.json", portrait),
        ("shots.json", include_bytes!("../watch/shots.json").to_vec()),
    ]);
    Ok(plan)
}

pub fn create(root: &Path, extra: &[String]) -> Result<Value> {
    let mut files = Files::new();
    let (plan, scene, readme) = match extra {
        [] => (
            FROSTBANK.as_bytes().to_vec(),
            include_str!("../frostbank.json"),
            include_str!("../PROJECT.md"),
        ),
        [name] if name == "--cedar" => (
            CEDAR.as_bytes().to_vec(),
            include_str!("../cedar.json"),
            include_str!("../CEDAR.md"),
        ),
        [name] if name == "--watch" => (
            watch(&mut files)?,
            include_str!("../watch/scene.json"),
            include_str!("../watch/README.md"),
        ),
        _ => bail!("Use init NEW_DIRECTORY [--cedar|--watch]"),
    };
    let camera = Scene::read(scene.as_bytes())?;
    let guide = Mission::read(&plan)?;
    let sample = guide.audit()?;
    ensure!(sample["success"] == true, "Starter guide failed its audit");
    files.extend([
        ("plan.json", plan),
        ("scene.json", scene.as_bytes().to_vec()),
        ("plan.schema.json", serde_json::to_vec_pretty(&schema())?),
        ("README.md", readme.as_bytes().to_vec()),
    ]);
    fs::create_dir(root).context("Choose a new directory under an existing parent")?;
    for (name, bytes) in &files {
        publish(&root.join(name), bytes).with_context(|| {
            format!("Project incomplete while writing {name}. Check the new folder.")
        })?;
    }
    Ok(
        json!({"version":1,"project":root,"files":files.iter().map(|(name,_)|name).collect::<Vec<_>>(),
    "plan_sha256":sample["plan_sha256"],"trace_sha256":sample["trace_sha256"],
    "ticks":guide.ticks(),"turns_per_second":camera.turns_per_second}),
    )
}
