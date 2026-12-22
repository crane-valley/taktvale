//! Author a four-seat expedition in a directory and rehearse it without opening a window.
mod atlas;
mod source;
#[cfg(test)]
mod tests;
mod weapon;

use super::{Scene, Take, Weather, digest, party, shot_list};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
pub use source::Problem;
use source::{Expedition, Files};
use std::path::Path;
use taktvale_action::frontier::Stage;

pub fn open(dir: &Path) -> Result<(Take, Scene, Weather)> {
    let project = source::compile(&source::load(dir)?)?;
    Ok((project.take, project.scene, project.weather))
}

fn inventory(files: &Files) -> Value {
    Value::Object(
        files
            .iter()
            .map(|(key, data)| {
                (
                    key.to_string(),
                    json!({"bytes":data.len(), "sha256":digest(data)}),
                )
            })
            .collect(),
    )
}

fn report(project: &Expedition, inputs: &Files) -> Value {
    let goal = &project.goals;
    let take = &project.take;
    let shots = shot_list(take, &project.scene);
    let mut issues = vec![];
    if take.stage != Stage::Won {
        issues.push(json!({"code":"no_delivery", "stage":take.stage}));
    }
    if take.local().tick > goal.finish_by {
        issues.push(json!({"code":"late", "by":take.local().tick - goal.finish_by}));
    }
    for (seat, hp) in project.hp.iter().enumerate() {
        if *hp < goal.min_hero_hp {
            issues.push(json!({"code":"low_hp", "seat":seat, "hp":hp}));
        }
    }
    for shot in &shots {
        if shot["status"] != "ready" && goal.shots.iter().any(|id| shot["id"] == *id) {
            issues.push(json!({"code":"missed_shot", "id":shot["id"], "reason":shot["status"]}));
        }
    }
    json!({
        "version":1,"title":project.title,"ok":issues.is_empty(),
        "goals":goal,"issues":issues,"inputs":inventory(inputs),
        "take":take.identity(),"hp":project.hp,"camp":project.camp,
        "cues":project.cues,"shots":shots
    })
}

fn export(project: &Expedition, tracks: [atlas::Track; 4], summary: &mut Value) -> Result<Files> {
    let mut output = Files::new();
    let entry = party::point(&project.take, false)?;
    output.insert("start.json", serde_json::to_vec(&entry)?);
    output.insert("save.json", serde_json::to_vec(&project.take.recording)?);
    output.insert(
        "index.html",
        atlas::page(project, tracks, summary)?.into_bytes(),
    );
    summary["outputs"] = inventory(&output);
    output.insert("report.json", serde_json::to_vec_pretty(summary)?);
    Ok(output)
}

fn verify(dir: &Path, expected: &Files) -> Result<()> {
    for (name, data) in expected {
        let actual = source::read(&dir.join(name), data.len()).context(*name)?;
        ensure!(*data == actual, "Project rebuild differs in {name}");
    }
    Ok(())
}

const USAGE: &str =
    "Use project new DIR, check DIR, build DIR OUT, verify OUT or weapon DIR RESULT OUT";

pub fn run(args: &[String]) -> Result<Value> {
    let [op, dir, other @ ..] = args else {
        bail!(USAGE);
    };
    let dir = Path::new(dir);
    if op == "new" && other.is_empty() {
        let template = source::example();
        source::publish(dir, &template)?;
        return Ok(json!({"version":1,"ok":true,"inputs":inventory(&template)}));
    }
    ensure!(
        matches!(op.as_str(), "check" | "verify") && other.is_empty()
            || op == "build" && other.len() == 1
            || op == "weapon" && other.len() == 2,
        USAGE
    );
    let mut inputs = source::load(dir)?;
    let transfer = if op == "weapon" {
        Some(weapon::apply(&mut inputs, Path::new(&other[0]))?)
    } else {
        None
    };
    let project = source::compile(&inputs)?;
    let tracks = atlas::tracks(project.take.local())?;
    let mut summary = report(&project, &inputs);
    if op == "check" {
        return Ok(summary);
    }
    let outputs = export(&project, tracks, &mut summary)?;
    if op == "verify" {
        verify(dir, &outputs)?;
    } else {
        let target = Path::new(other.last().expect("validated output argument"));
        inputs.extend(outputs);
        source::publish(target, &inputs)?;
        verify(target, &inputs)?;
    }
    if let Some(transfer) = transfer {
        summary["weapon"] = transfer;
    }
    Ok(summary)
}
