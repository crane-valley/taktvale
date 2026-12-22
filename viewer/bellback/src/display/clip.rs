//! Reuse one stage and walk forward through the journal, including unsampled ticks.
use super::{finish, frame, layers, open, publish, save_png, timing};
use crate::{
    Playback, Session,
    clip::{Plan, filename},
    digest,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_d3d12::Validation;

fn page(plan: &Plan) -> String {
    let p = &plan.report;
    let mark = p["anchor_index"].as_u64().unwrap() as usize;
    let last = plan.views.len() - 1;
    let shot = p["clip"]["shot"].as_str().unwrap();
    let motion = if p["frames"][0].get("guardian_motion").is_some() {
        let keys: Vec<_> = p["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                let g = &s["guardian_motion"];
                if g.is_null() {
                    return Value::Null;
                }
                let pose = &g["offset"];
                json!([
                    g["pattern"],
                    g["phase"],
                    g["phase_tick"],
                    g["phase_ticks"],
                    pose["turn_deg"],
                    pose["pitch_deg"],
                    pose["jaw_deg"],
                    pose["bell_deg"],
                    pose["lift_percent"]
                ])
            })
            .collect();
        Value::Array(keys)
    } else {
        Value::Null
    };
    include_str!("clip.html")
        .replace("@POSES@", &motion.to_string().replace('<', "\\u003c"))
        .replace("@TITLE@", &shot.replace('-', " "))
        .replace("@SHOT@", shot)
        .replace("@ANCHOR@", p["clip"]["anchor"].as_str().unwrap())
        .replace("@EVENT@", p["event"].as_str().unwrap())
        .replace("@AT@", &p["anchor_boundary"].to_string())
        .replace("@FPS@", &p["clip"]["fps"].to_string())
        .replace("@TICKS@", &p["step_ticks"].to_string())
        .replace("@MARK@", &mark.to_string())
        .replace("@LAST@", &last.to_string())
        .replace("@HERO@", &filename(mark))
        .replace("@FIRST@", &filename(0))
        .replace("@FINAL@", &filename(last))
}

pub(crate) fn write(game: &Session, plan: &Plan, dir: &Path) -> Result<Value> {
    ensure!(!dir.try_exists()?, "Use a fresh clip directory");
    let mut stage = open(game, Validation::Off)?;
    let mut play = Playback::new(&game.take)?;
    fs::create_dir(dir)?;
    for (leaf, data) in &plan.inputs {
        publish(&dir.join(leaf), data)?;
    }
    let schedule = serde_json::to_vec_pretty(&plan.report)?;
    publish(&dir.join("plan.json"), &schedule)?;
    let mut frames = Vec::with_capacity(plan.views.len());
    for (i, &(t, camera)) in plan.views.iter().enumerate() {
        play.seek(&game.take, t)?;
        let expected = &plan.report["frames"][i];
        ensure!(
            expected["state"] == play.trip.game().digest()
                && expected["trace"] == play.trip.game().trace(),
            "Rendered playback diverged at boundary {t}"
        );
        let image = game.prepare(&play, camera, game.scene.size)?;
        ensure!(
            expected["guardian_motion"] == json!(image.motion),
            "Motion changed at boundary {t}"
        );
        let pixels = stage.capture_posed(&frame(&game.scene, t, &image), layers(&image))?;
        let file = filename(i);
        // Keep the anchor byte-comparable with a single shot of the same view.
        let compression = (expected["offset_ticks"] != 0).then_some(png::Compression::Fast);
        let sha = save_png(&dir.join(&file), game.scene.size, &pixels, compression)?;
        frames.push(json!({"file":file,"png_sha256":sha,"gpu":timing(&stage)}));
    }
    let renderer = finish(&mut stage)?;
    let page = page(plan);
    ensure!(page.len() <= 65536, "Clip preview exceeds 64 KiB");
    publish(&dir.join("index.html"), page.as_bytes())?;
    let report = json!({"version":1,"plan_sha256":digest(&schedule),"page_sha256":digest(page.as_bytes()),
        "renderer":renderer,"frames":frames});
    publish(
        &dir.join("report.json"),
        &serde_json::to_vec_pretty(&report)?,
    )?;
    let mut result = json!({"version":1,"frames":frames.len(),"fps":plan.report["clip"]["fps"],
        "anchor_index":plan.report["anchor_index"],"anchor_boundary":plan.report["anchor_boundary"],
        "plan_sha256":report["plan_sha256"],"preview":"index.html","report":"report.json"});
    crate::take::describe_world(&mut result, &game.take.recording);
    Ok(result)
}
