use super::*;
use crate::{
    capture,
    director::{self, Anchors, Point, Shot},
    gpu,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
mod audit;
mod clip;

const PLAN_BYTES: usize = 16_384;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    boundary: u32,
    shot: Shot,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Story {
    version: u8,
    height: u32,
    hud: bool,
    guides: bool,
    views: Vec<Cue>,
}
impl Story {
    fn check(&self) -> Result<()> {
        ensure!(
            self.views
                .windows(2)
                .all(|p| p[0].boundary <= p[1].boundary),
            "Sort views by boundary"
        );
        director::Plan {
            version: self.version,
            height: self.height,
            markers: self.guides,
            diagnostics: false,
            shots: self.views.iter().map(|c| c.shot.clone()).collect(),
        }
        .checked()?;
        Ok(())
    }
    fn read(path: &Path) -> Result<Self> {
        let raw = bounded(path, PLAN_BYTES)?;
        let data: Self = serde_json::from_slice(&raw)?;
        let v: Value = serde_json::from_slice(&raw)?;
        ensure!(
            v["views"].as_array().is_some_and(|a| a
                .iter()
                .all(|c| c["shot"]["eye"].is_object() && c["shot"]["target"].is_object())),
            "Use named camera fields"
        );
        data.check()?;
        Ok(data)
    }
    fn size(&self) -> [u32; 2] {
        [self.height / 9 * 16, self.height]
    }
}
impl Trip<'_> {
    fn anchors(&self) -> Anchors {
        let mut values = Anchors::new();
        let g = self.game();
        for i in 0..4 {
            values.insert(format!("p{}", i + 1), self.feet(i) + Y * 1.12);
        }
        values.insert("traveler".into(), self.feet(self.slot) + Y * 1.12);
        if self.fighting() {
            let h = g.hunt();
            values.insert("guardian".into(), self.center() + Y * 2.);
            let z = h.zones(h.state().boss, h.state().tick.saturating_sub(1));
            values.insert("crown".into(), self.den() + metres(z.crown.at, [0; 3]));
            values.insert("shell".into(), self.den() + metres(z.shell.at, [0; 3]));
        }
        for site in &g.mission().land.sites {
            values.insert(format!("site-{}", site.id), self.chart.cell(site.at));
        }
        values
    }
    fn resolve(&self, shot: &Shot) -> Result<Lens> {
        let a = self.anchors();
        let lens = shot.lens(&a)?;
        let centre = if self.fighting() {
            self.den()
        } else {
            self.feet(self.slot)
        };
        ensure!(
            (lens.eye - centre).length() <= 42.
                && (shot.target.resolve(&a)? - centre).length() <= 50.,
            "Camera {} is outside the observed area",
            shot.name
        );
        ensure!(
            lens.eye.1 > self.chart.ground(lens.eye.0, lens.eye.2).max(0.) + Lens::NEAR,
            "Camera {} is below the ground or water",
            shot.name
        );
        Ok(lens)
    }
    fn cue(&self, name: &str, anchor: &str, eye: V, aim: V, fov_y: f32) -> Cue {
        let point = |v: V| Point {
            anchor: anchor.to_owned(),
            offset: v.array(),
        };
        let base = self.anchors()[anchor];
        let eye = self.above_ground(base + aim, base + eye, 0.86) - base;
        let shot = Shot {
            name: name.into(),
            eye: point(eye),
            target: point(aim),
            roll: 0.,
            fov_y,
        };
        let shot = if self.resolve(&shot).is_ok() {
            shot
        } else {
            self.overview(name)
        };
        Cue {
            boundary: self.at(),
            shot,
        }
    }
    fn overview(&self, name: &str) -> Shot {
        let lens = self.camera_view(16. / 9.);
        let pivot = self.feet(self.slot) + Y * 1.12;
        let point = |p: V| Point {
            anchor: "traveler".into(),
            offset: (p - pivot).array(),
        };
        Shot {
            name: name.into(),
            eye: point(lens.eye),
            target: point(lens.eye + lens.forward * 6.),
            roll: 0.,
            fov_y: 2. * (1. / lens.focal).atan().to_degrees(),
        }
    }
}

fn scene(t: &Trip<'_>, name: &str) -> Cue {
    let anchor = |kind| {
        format!(
            "site-{}",
            t.game()
                .mission()
                .land
                .sites
                .iter()
                .find(|s| s.kind == kind)
                .unwrap()
                .id
        )
    };
    match name {
        "valley" => t.cue(
            name,
            "traveler",
            V(-8.15, 3.33, -3.42),
            V(4.5, 0.18, -1.84),
            54.,
        ),
        "forge" => t.cue(
            name,
            &anchor(Kind::Forge),
            V(4.4, 2.7, 5.84),
            V(0., 1.6, -1.),
            51.,
        ),
        "hearth" => t.cue(
            name,
            &anchor(Kind::Hearth),
            V(-4.3, 2.62, 6.1),
            V(0., 1.41, -1.),
            53.,
        ),
        "arrival" => t.cue(
            name,
            &anchor(Kind::Den),
            V(-13.1, 6.94, 12.35),
            V(0., 1.87, 0.),
            53.,
        ),
        "contact" => t.cue(
            name,
            "crown",
            V(-4.81, 1.18, 6.12),
            V(-0.16, -0.41, 0.24),
            46.,
        ),
        "victory" => t.cue(name, "guardian", V(5.2, 1.1, -8.45), V(0., -0.73, 0.), 52.),
        "signal" => t.cue(
            name,
            &anchor(Kind::Beacon),
            V(7.25, 3.94, 2.5),
            V(0.1, 2.33, -0.35),
            52.,
        ),
        _ => Cue {
            boundary: t.at(),
            shot: t.overview(name),
        },
    }
}

fn play(m: &Mission) -> Result<Journal> {
    let mut journal = Journal::new(m.clone()).map_err(|e| anyhow!(e))?;
    while !journal.game().finished() {
        journal
            .step(journal.game().scripted())
            .map_err(|e| anyhow!(e))?;
    }
    Ok(journal)
}
fn storyboard(end: &Journal, slot: usize) -> Result<Story> {
    let record = end.save();
    let p = &end.game().state().progress;
    let mut cues = vec![(0, "valley")];
    for (t, d, n) in [
        (p.gear, 1, "forge"),
        (p.fire, 1, "hearth"),
        (p.entered, 1, "arrival"),
        (p.defeat, 22, "victory"),
        (p.returned, 17, "homeward"),
        (p.delivered, 1, "signal"),
    ] {
        if let Some(v) = t
            && v + d <= record.tick
        {
            cues.push((v + d, n));
        }
    }
    if cues.last().unwrap().0 != record.tick && cues.len() < 8 {
        cues.push((record.tick, "last"));
    }
    cues.sort_by_key(|p| p.0);
    let mut trip = Trip::new(&record.mission, slot)?;
    trip.record = Some(&record);
    let mut views = vec![];
    for (t, name) in cues {
        trip.seek(t)?;
        views.push(scene(&trip, name));
        if name == "arrival" {
            let initial = trip.game().hunt().state().boss.hp;
            while !trip.done() && trip.fighting() {
                trip.seek(trip.at() + 1)?;
                if trip.game().hunt().state().boss.hp < initial {
                    views.push(scene(&trip, "contact"));
                    break;
                }
            }
        }
    }
    let out = Story {
        version: 1,
        height: 720,
        hud: false,
        guides: false,
        views,
    };
    out.check()?;
    Ok(out)
}
fn describe(trip: &Trip<'_>, cue: &Cue, lens: Lens) -> Value {
    let g = trip.game();
    let s = g.state();
    let h = g.hunt().state();
    json!({"name":cue.shot.name,"boundary":trip.at(),"lens":lens.record(),"stage":s.stage,
        "state":g.digest(),"trace":g.trace(),"traveler":s.team[trip.slot],
        "camp":s.camp,"battle_tick":h.tick,"hp":h.boss.hp,"rewards":h.members.map(|m|m.rewards)})
}

fn walk(
    record: &Save,
    slot: usize,
    story: &Story,
    mut show: impl FnMut(&Trip<'_>, &Cue, Lens, Value) -> Result<()>,
) -> Result<()> {
    let mut trip = Trip::new(&record.mission, slot)?;
    trip.pilot = Pilot::Replay;
    trip.record = Some(record);
    for v in &story.views {
        trip.seek(v.boundary)?;
        let lens = trip.resolve(&v.shot)?;
        show(&trip, v, lens, describe(&trip, v, lens))?;
    }
    Ok(())
}
fn shoot(end: &Journal, slot: usize, story: Story, dir: &Path) -> Result<()> {
    ensure!(!dir.try_exists()?, "Use a new report directory");
    story.check()?;
    ensure!(
        !story.hud || !lighting::get().clean,
        "Disable HUD in the story for clean captures"
    );
    let record = end.save();
    let mut proof = vec![];
    walk(&record, slot, &story, |_, _, _, data| {
        proof.push(data);
        Ok(())
    })?;
    let size = story.size();
    let gpu = pollster::block_on(Gpu::camera(&land::horizon(), size))?;
    fs::create_dir(dir)?;
    let mut frames = vec![];
    let report = end.game().report();
    let mut notes = format!(
        "# Emberford expedition\n\nTraveler {} · {} × {} · Boundary {} · {}\n\nFinal inventory · {} timber, {} stone, {} berries\n\nParty rewards · {}\n\n[Lighting](look.json) · [Wind](wind.json) · [Effects](effects.json) · [Ground cover](cover.json) · [Trees](trees.json)\n",
        slot + 1,
        size[0],
        size[1],
        record.tick,
        report["stage"].as_str().unwrap(),
        end.game().state().camp.timber,
        end.game().state().camp.stone,
        end.game().state().camp.berries,
        report["rewards"]
    );
    walk(&record, slot, &story, |t, c, lens, data| {
        ensure!(proof[frames.len()] == data, "Replay mismatch");
        let image = t.frame(lens, story.hud, story.guides, |f| gpu.pixels(f))?;
        let name = &c.shot.name;
        let file = format!("shot-{name}.png");
        capture::png_at(&dir.join(&file), &image, size)?;
        let s = t.game().state();
        let stage = data["stage"].as_str().unwrap();
        notes.push_str(&format!(
            "\n## {name}\n\nBoundary {} · {stage} · Target `{}` · Warmth {}\n\n![{name}]({file})\n",
            c.boundary, c.shot.target.anchor, s.team[slot].warmth
        ));
        if t.fighting() {
            notes.push_str(&format!(
                "\nEncounter boundary {} · Guardian health {}\n",
                data["battle_tick"], data["hp"]
            ));
        }
        frames.push(json!({"evidence":data,"pixels":capture::digest(&image),"pages":gpu.page_stats(),"terrain":t.terrain.borrow().stats()}));
        Ok(())
    })?;
    let look = crate::look::save(dir, story.hud, true)?;
    let manifest = json!({"version":1,"slot":slot,"story":story,"run":report,"frames":frames,
        "look":look,"water":gpu.water_view(),"adapter":gpu.info.name,"models":crate::rig::identity(),
        "binary":capture::digest(&fs::read(std::env::current_exe()?)?),"shader":capture::digest(gpu::SOURCE.as_bytes())});
    write(&dir.join("save.json"), &serde_json::to_vec(&record)?)?;
    write(&dir.join("story.json"), &serde_json::to_vec_pretty(&story)?)?;
    write(&dir.join("REPORT.md"), notes.as_bytes())?;
    write(&dir.join("manifest.json"), &serde_json::to_vec(&manifest)?)?;
    println!(
        "{}",
        json!({"views":frames.len(),"slot":slot,"report":"REPORT.md","tick":record.tick,"stage":report["stage"],
        "state":record.state,"trace":record.trace,"pages":gpu.page_stats()})
    );
    Ok(())
}

pub(crate) fn retake(root: &Path, dir: &Path, is_clip: bool) -> Result<crate::look::Original> {
    if is_clip {
        return clip::retake(root, dir);
    }
    let (record, plan, manifest) = audit::check(root)?;
    let slot = serde_json::from_value::<usize>(manifest["slot"].clone())?;
    let original = crate::look::Original::report(
        root,
        manifest,
        plan.size(),
        plan.views
            .iter()
            .map(|v| format!("shot-{}.png", v.shot.name))
            .collect(),
    )?;
    shoot(
        &record.verify().map_err(anyhow::Error::msg)?,
        slot,
        plan,
        dir,
    )?;
    Ok(original)
}
fn gusts(record: &Save, slot: usize, boundary: u32) -> Result<Value> {
    let mut trip = Trip::new(&record.mission, slot)?;
    trip.pilot = Pilot::Replay;
    trip.record = Some(record);
    trip.seek(boundary)?;
    let lens = trip.camera_view(16. / 9.);
    let weather = lighting::get().wind;
    trip.frame(lens, false, false, |frame| {
        let mut grid = crate::wind::Volume::default();
        grid.refresh(weather, frame.seconds, frame.focus, &frame.moving.gusts);
        let members = (0..4).map(|i| {
            let at = trip.feet(i) + Y * 1.25;
            json!({"slot":i,"at":at.array(),"velocity_mps":grid.velocity(at).array()})
        }).collect::<Vec<_>>();
        Ok(json!({"boundary":boundary,"state":trip.game().digest(),"trace":trip.game().trace(),
            "weather":weather,"grid":grid.record(),"volume_sha256":capture::digest(grid.data.as_flattened()),"members":members}))
    })
}

pub(super) fn run(args: &[String], slot: usize) -> Result<()> {
    match args {
        [op, start, count, step, camera, dir, rest @ ..] if op == "clip" => {
            let tape = play(&mission(rest)?)?.save();
            clip::shoot(&tape, slot, [start, count, step], camera, Path::new(dir))
        }
        [op, file, start, count, step, camera, dir] if op == "clip-save" => {
            let tape = verified(Path::new(file))?.save();
            clip::shoot(&tape, slot, [start, count, step], camera, Path::new(dir))
        }
        [op, dir] if op == "clip-check" => clip::check(Path::new(dir)),
        [op, rest @ ..] if op == "shots" => {
            let record = play(&mission(rest)?)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&storyboard(&record, slot)?)?
            );
            Ok(())
        }
        [op, dir, rest @ ..] if op == "report" => {
            let record = play(&mission(rest)?)?;
            shoot(&record, slot, storyboard(&record, slot)?, Path::new(dir))
        }
        [op, save, dir] if op == "review" => {
            let record = verified(Path::new(save))?;
            shoot(&record, slot, storyboard(&record, slot)?, Path::new(dir))
        }
        [op, file, dir, rest @ ..] if op == "album" => shoot(
            &play(&mission(rest)?)?,
            slot,
            Story::read(Path::new(file))?,
            Path::new(dir),
        ),
        [op, save, file, dir] if op == "retake" => shoot(
            &verified(Path::new(save))?,
            slot,
            Story::read(Path::new(file))?,
            Path::new(dir),
        ),
        [op, b, rest @ ..] if op == "gusts" => {
            println!(
                "{}",
                gusts(&play(&mission(rest)?)?.save(), slot, b.parse()?)?
            );
            Ok(())
        }
        [op, file, b] if op == "gusts-save" => {
            println!(
                "{}",
                gusts(&verified(Path::new(file))?.save(), slot, b.parse()?)?
            );
            Ok(())
        }
        [op, b, dir, rest @ ..] if op == "frame" => {
            let end = play(&mission(rest)?)?;
            let record = end.save();
            let mut trip = Trip::new(&record.mission, slot)?;
            trip.record = Some(&record);
            trip.seek(b.parse()?)?;
            let story = Story {
                version: 1,
                height: 720,
                hud: !lighting::get().clean,
                guides: !lighting::get().clean,
                views: vec![scene(&trip, "player")],
            };
            shoot(&end, slot, story, Path::new(dir))
        }
        [op, a, b] if op == "compare" => audit::compare(a, b, false),
        [op, f, a, b] if op == "compare" && f == "--portable" => audit::compare(a, b, true),
        _ => bail!(
            "Expected frontier [--slot N] play | demo | record NEW | replay SAVE | resume SAVE NEW | smoke NEW | march NEW | bench STRIDE | shots | report DIR | review SAVE DIR | album PLAN DIR | retake SAVE PLAN DIR | frame TICK DIR | clip START COUNT STEP CAMERA DIR | clip-save SAVE START COUNT STEP CAMERA DIR | clip-check DIR | gusts TICK | gusts-save SAVE TICK | compare [--portable] DIR DIR. Append a mission file to commands without a save or comparison."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_sequence_follows_events_and_rejects_bad_inputs() -> Result<()> {
        let mut mission = mission(&[])?;
        for delay in [0, 24] {
            mission.controls = (0..4)
                .map(|slot| frontier::Span {
                    slot,
                    tick: 901,
                    ticks: 1 + delay,
                    input: Input::default(),
                })
                .collect();
            let end = play(&mission)?;
            let plan = storyboard(&end, 0)?;
            assert_eq!(plan.views.len(), 8);
            let tape = end.save();
            let mut trip = Trip::new(&mission, 0)?;
            trip.record = Some(&tape);
            let hit = plan
                .views
                .iter()
                .find(|v| v.shot.name == "contact")
                .unwrap()
                .boundary;
            let mut source = Game::new(mission.clone()).unwrap();
            while !source.finished() && source.hunt().state().boss.hp == mission.boss.health {
                source.step(source.scripted()).unwrap();
            }
            assert_eq!(hit, source.state().tick);
            assert!(hit > 964);
            trip.seek(hit - 1)?;
            assert_eq!(trip.game().hunt().state().boss.hp, mission.boss.health);
            trip.seek(hit)?;
            assert!(trip.game().hunt().state().boss.hp < mission.boss.health);
            walk(&tape, 0, &plan, |trip, c, lens, row| {
                assert_eq!(c.boundary, trip.at());
                assert_eq!(row["trace"], trip.game().trace());
                assert!(lens.eye.1 > trip.chart.ground(lens.eye.0, lens.eye.2) + Lens::NEAR);
                Ok(())
            })?;
            let mut bad = plan.clone();
            bad.views.swap(0, 1);
            assert!(bad.check().is_err());
            bad = plan.clone();
            bad.views[0].shot.name = "../lake".to_owned();
            assert!(bad.check().is_err());
            let mut shot = plan.views[0].shot.clone();
            shot.eye.offset = [1., -20., 0.];
            assert!(trip.resolve(&shot).is_err());
            shot.eye.offset = [50., 10., 0.];
            assert!(trip.resolve(&shot).is_err());
            shot.eye.anchor = "unknown".into();
            assert!(trip.resolve(&shot).is_err());
        }
        Ok(())
    }
    #[test]
    fn a_partial_journal_never_invents_future_milestones() -> Result<()> {
        let m = mission(&[])?;
        let mut prefix = Journal::new(m).unwrap();
        for at in [0, 54, 901, 950, 964, 1263, 3425, 3525, 3791] {
            while prefix.game().state().tick < at {
                prefix.step(prefix.game().scripted()).unwrap();
            }
            let story = storyboard(&prefix, 2)?;
            assert_eq!(story.views.last().unwrap().boundary, at);
            walk(&prefix.save(), 2, &story, |_, _, _, _| Ok(()))?;
        }
        Ok(())
    }
}
