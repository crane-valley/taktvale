use super::{
    decorate, diff,
    project::{Edit, Garden, Patch, Session, Time, put},
    proof, sight,
};
use crate::{
    actors, capture,
    gpu::{Frame, Gpu, H, Mode, W},
    world::Stage,
};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::Write as _,
    path::Path,
};

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Pass {
    #[default]
    Colour,
    Depth,
    Contact,
}
impl From<Pass> for Mode {
    fn from(v: Pass) -> Self {
        match v {
            Pass::Colour => Self::Colour,
            Pass::Depth => Self::Depth,
            Pass::Contact => Self::Contact,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    tick: u32,
    camera: Option<String>,
    light: Option<Time>,
    #[serde(default)]
    mode: Pass,
    #[serde(default)]
    reframe: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    version: u8,
    frames: Vec<Item>,
}

impl Plan {
    fn check(&self, s: &Session) -> Result<()> {
        ensure!(
            self.version == 1 && (1..=16).contains(&self.frames.len()),
            "Expected plan 1 with one through 16 frames"
        );
        for item in &self.frames {
            ensure!(item.tick <= s.track.last(), "Frame outside the route");
            ensure!(
                item.camera.as_ref().is_none_or(|name| s
                    .project
                    .cameras
                    .shots
                    .iter()
                    .any(|k| k.name == *name)),
                "Unknown camera"
            );
        }
        Ok(())
    }
}
struct Camera {
    garden: Garden,
    stage: Stage,
    gpu: Gpu,
}
impl Camera {
    fn new(s: &Session) -> Result<Self> {
        let garden = s.project.garden;
        let stage = Stage::build(&garden.base())?;
        ensure!(
            stage.origin == [0; 3],
            "Project needs local studio coordinates"
        );
        let gpu = pollster::block_on(Gpu::camera(&stage.geometry, [W, H]))?;
        Ok(Self { garden, stage, gpu })
    }
    fn write(&mut self, s: &Session, mode: Mode, out: &Path) -> Result<Value> {
        ensure!(self.garden == s.project.garden, "Cannot mix gardens");
        let lens = s.view()?;
        let mut moving = actors::actors(&s.track.room, &self.stage, &s.play, mode);
        decorate(&s.project.props, &mut moving);
        self.gpu.set_light(s.project.light as u8);
        let scene = self.gpu.pixels(&Frame {
            lens,
            focus: self.stage.focus,
            seconds: s.play.state().tick as f32 / 60.,
            mode,
            moving: &moving,
            overlay: &[],
        })?;
        s.export(out)?;
        capture::png(&out.join("view.png"), &scene)?;
        proof::record(s, mode, &self.gpu, out, &scene, None)?;
        Ok(
            json!({"revision":s.project.id(),"trajectory":s.track.digest,
            "tick":s.project.tick,"camera":s.project.camera,"light":s.project.light,"mode":format!("{mode:?}"),
            "complete":s.track.complete,"pickups":s.track.pickups.len(),"total":s.project.beacons.len(),
            "returns":s.track.returns.len(),"first_return":s.track.returns.first(),"sight":sight::current(s)?,"view":capture::digest(&scene)}),
        )
    }
}
pub fn one(s: &Session, out: &Path) -> Result<Value> {
    ensure!(!out.try_exists()?, "Choose a new directory");
    let frame = Camera::new(s)?.write(s, Mode::Colour, out)?;
    Ok(json!({"version":1,"frame":frame,"image":out.join("view.png")}))
}

struct Album {
    camera: Camera,
    frames: Vec<Value>,
    notes: String,
}
impl Album {
    fn new(s: &Session, out: &Path, title: &str) -> Result<Self> {
        ensure!(!out.try_exists()?, "Choose a new directory");
        let camera = Camera::new(s)?;
        fs::create_dir(out)?;
        Ok(Self {
            camera,
            frames: vec![],
            notes: format!("# {}  /  {title}\n\n", s.project.garden.name()),
        })
    }
    fn add(&mut self, s: &Session, out: &Path, mode: Mode, name: &str, label: &str) -> Result<()> {
        let mut frame = self.camera.write(s, mode, &out.join(name))?;
        let shot = &s.project.camera;
        let tick = s.project.tick;
        let light = s.project.light.name();
        let clear = frame["sight"]["clear"].as_u64().unwrap();
        let image = format!("{name}/view.png");
        let outcome = if s.track.complete {
            "Complete"
        } else {
            "Incomplete"
        };
        writeln!(
            self.notes,
            "## {label} · {shot} · input {tick}\n\n![{shot} at input {tick}]({image})\n"
        )?;
        writeln!(
            self.notes,
            "{light} · {mode:?} · {clear}/5 clear sight samples against collision boxes.\n"
        )?;
        let returns = match s.track.returns.len() {
            0 => "No returns".into(),
            1 => "One return".into(),
            n => format!("{n} returns"),
        };
        writeln!(
            self.notes,
            "{outcome} route · {}/{} cranes · {returns}. [Project]({name}/project.json) · [Replay report]({name}/report.json) · [Render settings]({name}/render.json)\n",
            s.track.pickups.len(),
            s.project.beacons.len()
        )?;
        if !s.track.returns.is_empty() {
            writeln!(
                self.notes,
                "First return at input {}.\n",
                s.track.returns[0]
            )?;
        }
        frame["image"] = json!(image);
        self.frames.push(frame);
        Ok(())
    }
    fn finish(self, out: &Path) -> Result<Value> {
        let mut f = File::create_new(out.join("REPORT.md"))?;
        f.write_all(self.notes.as_bytes())?;
        f.sync_all()?;
        let data = json!({"version":1,"frames":self.frames});
        put(&out.join("frames.json"), &data)?;
        Ok(
            json!({"version":1,"report":out.join("REPORT.md"),"manifest":out.join("frames.json"),"frames":self.frames}),
        )
    }
}
pub fn series(mut s: Session, plan: Plan, out: &Path) -> Result<Value> {
    plan.check(&s)?;
    let original = s.project.clone();
    let mut album = Album::new(&s, out, "Replay views")?;
    for (index, item) in plan.frames.into_iter().enumerate() {
        let mut p = original.clone();
        if let Some(name) = item.camera {
            p.camera = name;
        }
        if let Some(light) = item.light {
            p.light = light;
        }
        p.tick = item.tick;
        s.replace(p)?;
        if item.reframe {
            let shot = sight::proposal(&s)?;
            s.apply([Edit::Camera { shot }])?;
        }
        let n = index + 1;
        album.add(
            &s,
            out,
            item.mode.into(),
            &format!("frame-{n:02}"),
            &format!("Frame {n:02}"),
        )?;
    }
    album.finish(out)
}

fn cell(v: &Value) -> String {
    if v.is_f64() {
        (v.as_f64().unwrap() as f32).to_string()
    } else {
        v.to_string()
    }
}
pub fn report(mut after: Session, patch: Patch, out: &Path) -> Result<Value> {
    let project = after.project.clone();
    after.patch(patch)?;
    let before = Session::new(project)?;
    let changes = diff::diff(&before.project, &after.project);
    let mut album = Album::new(&before, out, "Proposed edit")?;
    let summary = if before.track.digest == after.track.digest {
        "The replay trajectory is unchanged."
    } else {
        "The replay trajectory changes."
    };
    writeln!(
        album.notes,
        "{summary} [All {} changed fields](changes.json)\n",
        changes.len()
    )?;
    if !changes.is_empty() {
        writeln!(
            album.notes,
            "| Project field | Before | After |\n| --- | --- | --- |"
        )?;
        for c in changes.iter().take(16) {
            writeln!(
                album.notes,
                "| `{}` | `{}` | `{}` |",
                c.path,
                cell(&c.before),
                cell(&c.after)
            )?;
        }
        writeln!(album.notes)?;
    }
    put(&out.join("changes.json"), &changes)?;
    album.add(&before, out, Mode::Colour, "before", "Before")?;
    album.add(&after, out, Mode::Colour, "after", "After")?;
    album.finish(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_plans_are_rejected_before_gpu_startup() {
        let s = super::super::example("lotus").unwrap();
        for frames in [
            vec![],
            vec![json!({"tick":9000})],
            vec![json!({"tick":40,"camera":"missing"})],
            vec![json!({"tick":5}); 17],
        ] {
            let p: Plan = serde_json::from_value(json!({"version":1,"frames":frames})).unwrap();
            assert!(p.check(&s).is_err());
        }
        assert!(
            serde_json::from_value::<Plan>(
                json!({"version":1,"frames":[{"tick":1,"file":"arbitrary"}]})
            )
            .is_err()
        );
        let p: Plan = serde_json::from_value(super::super::schema()["frames"].clone()).unwrap();
        p.check(&s).unwrap();
    }
}
