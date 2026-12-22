//! Inspect the same moments on a headless system or capture them on the native stage.
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub mod album;
mod shots;
use crate::{Launch, Session, Source, field, input, project, report};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use taktvale_action::crossing::{Host, Mission, compose};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub shots: Option<PathBuf>,
    pub output: Option<PathBuf>,
    problem: Option<Value>,
}

impl Request {
    pub fn compose(&mut self, path: &Path) -> Result<Source> {
        let report = compose::compile(&input(path, compose::MAX_BRIEF)?)?;
        self.problem = Some(report["composition"]["problem"].clone());
        let data = project::plan_bytes(&report["crossing"])?;
        Ok(Source::Plan(Box::new(Mission::read(&data)?)))
    }
}

pub fn run(config: &Launch, job: &Request) -> Result<Value> {
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    ensure!(
        job.output.is_none(),
        "Use storyboard without --out for CPU inspection. Rendering requires Windows x64"
    );
    let limit = config.source.limit();
    let audit = match &config.source {
        Source::Plan(m) => m.audit()?,
        Source::Recording(t) => t.audit()?,
    };
    let detail = &audit["audit"];
    let issue = job.problem.as_ref().unwrap_or(&Value::Null);
    let events = shots::locate(detail, issue, limit)?;
    let scene = config.scene;
    let shots = shots::plan(&config.source, scene.camera, &events, job.shots.as_deref())?;
    let mut game = Session::open(&config.source, 0, false, Host::Offline)?;
    let land = field::landscape(&scene, &game)?;
    let mut board = json!({"version":1,"scene":scene,"plan_sha256":audit["plan_sha256"],
        "trace_sha256":audit["trace_sha256"],"source":if job.problem.is_some(){json!("tasks")}else{detail["source"].clone()},
        "through":limit,"end":detail["end"],"unmet":detail["unmet"],
        "outcome":if !issue.is_null(){"assignment_failed"}else if limit<config.source.mission().ticks(){"partial"}
            else if audit["success"]==true{"complete"}else{"missed_goals"},
        "problem":issue,"events":events,"rendered":false});

    #[cfg(all(windows, target_arch = "x86_64"))]
    let mut render = job
        .output
        .as_ref()
        .map(|dir| crate::display::Album::open(dir, config, &land, shots.len()))
        .transpose()?;
    let mut frames = Vec::with_capacity(shots.len());
    for shot in shots {
        while game.tick() < shot.tick {
            game.step(None)?;
        }
        ensure!(game.tick() == shot.tick, "Shot order changed");
        let view = crate::Scene {
            camera: shot.camera,
            ..scene
        };
        let cast = config.cast(&game, &view, None)?;
        let data = report(&game, &view, &land, &cast)?;
        let mut frame = serde_json::to_value(shot)?;
        for key in [
            "poses",
            "players_px",
            "fox_px",
            "hearth_px",
            "depot_px",
            "actor_triangles",
        ] {
            if let Some(value) = data.get(key) {
                frame[key] = value.clone();
            }
        }
        let replay = &data["session"]["replay"];
        frame["trace_sha256"] = replay["trace_sha256"].clone();
        frame["state"] = replay["state"].clone();
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(render) = &mut render {
            render.capture(&game, &view, &cast, &mut frame)?;
        }
        frames.push(frame);
    }
    board["shots"] = Value::Array(frames);
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let Some(render) = render {
        render.publish(config, &mut board)?;
    }
    Ok(board)
}
