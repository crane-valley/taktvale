//! Optional offline view of a recorded hit and the tested button edits.
use crate::{
    Camera, Scene, Take, Weather,
    scene::{Focus, Shot},
    take::Event,
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use taktvale_action::frontier::{contact::evasion::Evasion, crew::Recording};

pub(super) struct Study {
    evidence: Evasion,
    branch: Option<Recording>,
    pub report: Value,
}

impl Study {
    pub fn search(take: &Take, boundary: u32, slot: u8) -> Result<Self> {
        let evidence = take
            .local()
            .evade(boundary, slot)
            .map_err(anyhow::Error::msg)?;
        let branch = evidence
            .save
            .as_ref()
            .map(|s| take.capture(s.clone()))
            .transpose()?;
        let mut report = json!(evidence);
        if take.placement.is_some() {
            report["save"] = json!(branch);
            take.describe_boundary(&mut report, boundary);
            crate::take::describe_world(&mut report, &take.recording);
        }
        Ok(Self {
            evidence,
            branch,
            report,
        })
    }
}

pub(super) fn write(
    root: &Path,
    original: &Recording,
    study: &Study,
    mut scene: Scene,
    mut camera: Camera,
    weather: Weather,
) -> Result<()> {
    let report = &study.evidence;
    let page = page(report)?;
    // A successful branch can remove the hurt marker. Bind both views to
    // the selected player and use the original numeric boundary instead.
    if matches!(camera.focus, Focus::Event | Focus::Landmark(_)) {
        camera.focus = Focus::Player;
    }
    camera.subject = None;
    scene.seat = usize::from(report.slot);
    scene.camera = camera;
    scene.shots = vec![Shot {
        id: "entry".into(),
        event: Event::Entry,
        shift: 0,
        camera,
    }];
    let view = serde_json::to_vec_pretty(&scene)?;
    Scene::read(&view)?;
    fs::create_dir(root).context("Choose a new directory for the dodge study")?;
    let write = |name: &str, bytes: &[u8]| -> Result<()> {
        File::create_new(root.join(name))?.write_all(bytes)?;
        Ok(())
    };
    write("scene.json", &view)?;
    write("wind.json", &serde_json::to_vec_pretty(&weather)?)?;
    write("original.json", &serde_json::to_vec(original)?)?;
    let data = match original {
        Recording::Local(_) => serde_json::to_vec(report)?,
        Recording::Placed(_) => serde_json::to_vec(&study.report)?,
    };
    write("report.json", &data)?;
    if let Some(save) = &study.branch {
        write("branch.json", &serde_json::to_vec(save)?)?;
    }
    write("index.html", page.as_bytes())
}

fn page(r: &Evasion) -> Result<String> {
    // Only the measured results are needed offline. Keep the two replay
    // documents in their own files, including any authored mission strings.
    let study = json!({
        "boundary": r.boundary, "slot": r.slot, "window":r.original.window,
        "damage":r.original.hp_removed,"recorded":r.original_end,
        "trials":r.trials,"selected":r.selected,"changes":r.changes,
    });
    let data = serde_json::to_string(&study)?.replace('<', "\\u003c");
    Ok(include_str!("evasion.html").replace("__EVASION__", &data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Source, Take};

    #[test]
    fn the_offline_report_contains_only_the_selected_evidence() -> Result<()> {
        let source = Take::load(&Source::Sample)?;
        let report = source.local().evade(1020, 3).map_err(anyhow::Error::msg)?;
        let html = page(&report)?;
        assert!(report.save.is_some());
        assert!(!html.contains("__EVASION__") && !html.contains(&source.local().trace));
        let data = html
            .split_once("id=\"evidence\">")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        let data: serde_json::Value = serde_json::from_str(data)?;
        assert_eq!(data["trials"], json!(report.trials));
        assert_eq!(data["changes"], json!(report.changes));
        assert_eq!(data["selected"], json!(report.selected));
        assert!(data.get("save").is_none());
        Ok(())
    }
}
