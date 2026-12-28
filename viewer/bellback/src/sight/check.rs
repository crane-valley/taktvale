//! Check named compositions at several replay boundaries with one static mesh.
mod fit;
mod schedule;
#[cfg(test)]
mod tests;

use super::{Coverage, Scenery, Study, scenery, subjects};
use crate::{Camera, Playback, Scene, Session};
use anyhow::{Result, ensure};
use fit::Proposal;
use schedule::{Request, Rule, Visit};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use taktvale_expedition::{identity, publish};

pub(crate) const LIMIT: usize = 16384;

#[derive(Serialize)]
struct Frame {
    boundary: u32,
    offset: i32,
    ok: bool,
    clear: Vec<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    failures: Vec<Value>,
}

fn measure(study: &Study<'_>, rule: &Rule, visit: Visit, camera: Camera) -> Result<(Frame, usize)> {
    let image = study
        .game
        .prepare(study.play, camera, study.game.scene.size)?;
    let (view, _) = study.frame(&image);
    let mut clear = Vec::new();
    let mut failures = Vec::new();
    for goal in &rule.subjects {
        let Some(item) = view.iter().find(|s| s.id == goal.id) else {
            clear.push(0);
            failures.push(json!({"id":goal.id,"reason":"absent"}));
            continue;
        };
        clear.push(item.clear);
        if item.clear < goal.min_clear {
            let missed: Vec<_> = item.samples.iter().enumerate()
                .filter(|(_,s)| s.status != super::Status::Clear)
                .map(|(n,s)| json!({"probe":super::PROBES[n],"status":s.status,"blocker":s.blocker}))
                .collect();
            failures.push(json!({"id":goal.id,"reason":"visibility","missed":missed}));
        }
    }
    Ok((
        Frame {
            boundary: visit.at,
            offset: visit.offset,
            ok: failures.is_empty(),
            clear,
            failures,
        },
        image.seat,
    ))
}

struct Check<'a> {
    rule: &'a Rule,
    index: Result<usize, &'static str>,
    frames: Vec<Frame>,
    proposals: Vec<Proposal>,
    shortlisted: usize,
    rebuilt: usize,
}

impl Check<'_> {
    fn study<'a>(
        &self,
        game: &'a Session,
        play: &'a Playback,
        scenery: &'a Scenery,
    ) -> Result<Study<'a>> {
        let mut actors = subjects(game, play)?;
        actors.retain(|subject| self.rule.subjects.iter().any(|goal| goal.id == subject.id));
        Ok(Study {
            game,
            play,
            scenery,
            actors,
        })
    }

    fn sample(&mut self, visit: Visit, study: &Study<'_>) -> Result<()> {
        let camera = study.game.scene.shots[self.index.unwrap()].view(&study.game.take.marks);
        let (frame, seat) = measure(study, self.rule, visit, camera)?;
        if study.actors.len() != self.rule.subjects.len() {
            self.proposals.clear();
        } else if !frame.ok && self.frames.iter().all(|f| f.ok) {
            self.proposals = fit::shortlist(study, camera, seat, self.rule)?;
            self.shortlisted = self.proposals.len();
        }
        self.frames.push(frame);
        Ok(())
    }

    fn passes(&self) -> bool {
        self.index.is_ok()
            && self.frames.len() == self.rule.offsets.len()
            && self.frames.iter().all(|f| f.ok)
    }

    fn replacement(&self) -> Option<&Proposal> {
        self.proposals
            .iter()
            .find(|p| p.frames.len() == self.rule.offsets.len())
    }

    fn report(&self) -> Value {
        let mut result = json!({
            "id":self.rule.id, "subjects":self.rule.subjects,
            "ok":self.passes(), "frames":self.frames,
            "shortlisted":self.shortlisted, "rebuilt":self.rebuilt
        });
        match self.index {
            Err(reason) => result["reason"] = json!(reason),
            Ok(index) => {
                result["pointer"] = json!(format!("/shots/{index}/camera"));
                if let Some(fit) = self.replacement() {
                    result["proposal"] = json!({"camera":fit.camera, "frames":fit.frames});
                }
            }
        }
        result
    }
}

fn review<'a>(game: &Session, request: &'a Request) -> Result<Vec<Check<'a>>> {
    let mut visits = Vec::new();
    let mut checks: Vec<_> = request
        .shots
        .iter()
        .enumerate()
        .map(|(i, rule)| Check {
            rule,
            index: rule.schedule(game, i, &mut visits),
            frames: Vec::new(),
            proposals: Vec::new(),
            shortlisted: 0,
            rebuilt: 0,
        })
        .collect();
    if visits.is_empty() {
        return Ok(checks);
    }
    visits.sort_by_key(|v| v.at);
    let terrain = scenery(game)?;
    let mut play = game.playback(&game.take)?;
    for &visit in &visits {
        play.seek(&game.take, visit.at)?;
        let check = &mut checks[visit.rule];
        let study = check.study(game, &play, &terrain)?;
        check.sample(visit, &study)?;
    }
    // Replay candidates in order, including frames before the first failure.
    // This also rebuilds camera-dependent geometry and the physics history.
    if checks.iter().any(|c| !c.proposals.is_empty()) {
        let mut replay = game.playback(&game.take)?;
        for visit in visits {
            let check = &mut checks[visit.rule];
            if !check.proposals.is_empty() {
                replay.seek(&game.take, visit.at)?;
                let study = check.study(game, &replay, &terrain)?;
                check.rebuilt += fit::verify(&study, check.rule, visit, &mut check.proposals)?;
            }
        }
    }
    Ok(checks)
}

fn encode(scene: &Scene) -> Result<Vec<u8>> {
    let compact = serde_json::to_vec(scene)?;
    let mut data = serde_json::to_vec_pretty(scene)?;
    data.push(b'\n');
    if data.len() > LIMIT {
        data.clone_from(&compact);
    }
    ensure!(
        serde_json::to_vec(&Scene::read(&data)?)? == compact,
        "Scene round trip changed"
    );
    Ok(data)
}

pub(crate) fn run(mut game: Session, data: &[u8], output: Option<&Path>) -> Result<Value> {
    let request = Request::parse(data)?;
    let checks = review(&game, &request)?;
    let passed = checks.iter().all(Check::passes);
    let ready = checks
        .iter()
        .all(|c| c.passes() || c.replacement().is_some());
    let mut report = json!({
        "version":1,"kind":"sight_check","take":game.take.identity(),"wind":game.weather,
        "input_scene_blake3_256":identity(&serde_json::to_vec(&game.scene)?),
        "request_blake3_256":identity(data),
        "ok":passed, "before_ok":passed, "can_fit":ready, "written":false,
        "margin":super::MARGIN, "sampling":"undeformed_cpu_mesh",
        "shots":checks.iter().map(Check::report).collect::<Vec<_>>()
    });
    if let Some(path) = output
        && ready
    {
        for check in &checks {
            if let Some(proposal) = check.replacement() {
                game.scene.shots[check.index.unwrap()].camera = proposal.camera;
            }
        }
        let data = encode(&game.scene)?;
        publish(path.as_os_str(), &data).map_err(anyhow::Error::msg)?;
        report["ok"] = json!(true);
        report["written"] = json!(true);
        report["output_file_blake3_256"] = json!(identity(&data));
    }
    Ok(report)
}
