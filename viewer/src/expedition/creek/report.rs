//! Derive every filename and lens from bounded inputs, including when reading old evidence.
use super::{
    Arc, Client, Pack, Path, Selection, Site, animate, capture, exact, frame, fs, geometry,
    load_archive, scene::Scene, trail,
};
use crate::{gpu::woodland, look};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Write;

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Plan {
    Shot {
        camera: String,
        tick: u32,
    },
    Album {
        tick: u32,
    },
    Clip {
        camera: String,
        first: u32,
        count: u32,
        stride: u32,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    camera: String,
    tick: u32,
    file: String,
    lens: Value,
    pixels: String,
}
impl Plan {
    fn check_history(&self, enabled: bool) -> Result<()> {
        ensure!(
            !enabled
                || matches!(
                    self,
                    Self::Clip {
                        stride: 1..=4,
                        count: 2..,
                        ..
                    }
                ),
            "Wind history needs a clip of at least two frames with a stride of one to four ticks"
        );
        Ok(())
    }

    fn schedule(&self, scene: &Scene, size: [u32; 2]) -> Result<Vec<Evidence>> {
        ensure!(
            matches!(
                size,
                [1280, 720] | [1920, 1080] | [2560, 1440] | [3840, 2160]
            ),
            "Unsupported dimensions"
        );
        let ground = super::ground::Ground::new(scene);
        let mut frames = vec![];
        let mut add = |name: &str, tick: u32, file: String| -> Result<()> {
            ensure!(tick <= 1_000_000, "Tick out of range");
            let shot = if name == "walk" {
                ensure!(tick <= scene.end(), "Walk ends at tick {}", scene.end());
                trail::route(scene, ground, tick)
            } else {
                *scene.cameras.get(name).context("Unknown camera")?
            };
            let lens = shot.lens(size[0] as f32 / size[1] as f32)?.record();
            frames.push(Evidence {
                camera: name.to_owned(),
                tick,
                file,
                lens,
                pixels: String::new(),
            });
            Ok(())
        };
        match self {
            Self::Shot { camera, tick } => add(camera, *tick, format!("{camera}.png"))?,
            Self::Album { tick } => {
                for name in scene.cameras.keys() {
                    add(name, *tick, format!("{name}.png"))?;
                }
            }
            Self::Clip {
                camera,
                first,
                count,
                stride,
            } => {
                ensure!(
                    (1..=1800).contains(count) && (1..=600).contains(stride),
                    "Use 1 to 1800 frames and a stride of 1 to 600 ticks"
                );
                ensure!(
                    u64::from(*count) * u64::from(size[0] * size[1]) * 4 <= 12u64 << 30,
                    "Limit a clip to 12 GiB of uncompressed frames"
                );
                for i in 0..*count {
                    let tick = first.checked_add(i * stride).context("Tick overflow")?;
                    add(camera, tick, format!("frame-{i:04}.png"))?;
                }
            }
        }
        Ok(frames)
    }
}
fn same_schedule(left: &[Evidence], right: &[Evidence]) -> Result<()> {
    ensure!(left.len() == right.len(), "Changed frame count");
    for (a, b) in left.iter().zip(right) {
        ensure!(
            a.camera == b.camera
                && a.tick == b.tick
                && a.file == b.file
                && capture::close(&a.lens, &b.lens),
            "Changed camera, tick or filename for {}",
            b.file
        );
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    version: u8,
    size: [u32; 2],
    plan: Plan,
    scene_sha256: String,
    directory_sha256: String,
    binary: String,
    shader: String,
    adapter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    renderer: Option<Value>,
    look: Value,
    frames: Vec<Evidence>,
}

pub fn save(path: &Path, s: &str) -> Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(s.as_bytes())?;
    file.flush()?;
    Ok(())
}
fn row(dir: &Path, item: &Evidence, size: [u32; 2]) -> Result<Vec<u8>> {
    let path = dir.join(&item.file);
    ensure!(
        look::metadata(&path)?.is_some_and(|m| m.is_file()),
        "Expected a regular image"
    );
    capture::read_pixels(&path, &json!(item.pixels), size)
}
impl Report {
    fn native_mode(&self, field: &str, expected: &str) -> Result<bool> {
        let Some(renderer) = self.renderer.as_ref() else {
            return Ok(false);
        };
        let Some(mode) = renderer.get(field) else {
            return Ok(false);
        };
        ensure!(
            mode == expected
                && renderer
                    .get("implementation")
                    .is_some_and(|v| v == "taktvale-d3d12"),
            "Invalid {field} renderer record"
        );
        Ok(true)
    }

    fn indirect(&self) -> Result<bool> {
        self.native_mode("draws", "indirect-v1")
    }

    fn split_particles(&self) -> Result<bool> {
        self.native_mode("particle_blend", "split-4x-v1")
    }

    fn history(&self) -> Result<bool> {
        self.native_mode("temporal", "wind-v1")
    }

    fn markdown(&self, changed: Option<usize>) -> String {
        let count = self.frames.len();
        let mut body = format!(
            "# Fir Creek\n\n{} frames at {} × {}. The clock runs at 60 ticks per second.\n\n",
            count, self.size[0], self.size[1]
        );
        body.push_str("[Scene](scene.json) · [Lighting](look.json) · [Wind](wind.json) · [Fire](effects.json) · [Capture record](creek.json)\n\n");
        if let Some(n) = changed {
            body.push_str(&format!(
                "[Retake comparison](retake.json) found {n} changed frames out of {count}.\n\n"
            ));
        }
        let picks = if matches!(self.plan, Plan::Clip { .. }) {
            count.min(5)
        } else {
            count
        };
        for i in 0..picks {
            let index = i * (count - 1) / (picks - 1).max(1);
            let item = &self.frames[index];
            body.push_str(&format!(
                "## {} at tick {}\n\n![{}]({})\n\n",
                item.camera, item.tick, item.camera, item.file
            ));
        }
        body.push_str(&format!(
            "## Sources\n\nScene SHA-256 `{}`\n\nForest directory SHA-256 `{}`\n\nArtwork from [Poly Haven](https://polyhaven.com/) under [CC0](https://polyhaven.com/license).\n",
            self.scene_sha256,self.directory_sha256
        ));
        body
    }
    fn read(dir: &Path) -> Result<(Self, Scene)> {
        ensure!(
            look::metadata(dir)?.is_some_and(|m| m.is_dir()),
            "Expected a capture directory"
        );
        let bytes = look::read_regular(&dir.join("creek.json"), 5 << 20)?;
        let report: Self = serde_json::from_slice(&bytes)?;
        let scene = Scene::read(Some(&dir.join("scene.json")))?;
        ensure!(
            report.version == 1 && scene.digest()? == report.scene_sha256,
            "Changed scene or version"
        );
        ensure!(
            [&report.directory_sha256, &report.binary, &report.shader]
                .iter()
                .all(|h| h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit())),
            "Invalid source record"
        );
        ensure!(look::verify(dir, &report.look)?, "Missing look");
        report.indirect()?;
        report.split_particles()?;
        report.plan.check_history(report.history()?)?;
        same_schedule(&report.frames, &report.plan.schedule(&scene, report.size)?)?;
        let mut images = 0;
        for file in fs::read_dir(dir)? {
            if file?
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            {
                images += 1;
            }
        }
        ensure!(
            images == report.frames.len(),
            "Unexpected number of PNG files"
        );
        for item in &report.frames {
            row(dir, item, report.size)?;
        }
        Ok((report, scene))
    }
}

pub fn check(dir: &Path) -> Result<()> {
    let (report, scene) = Report::read(dir)?;
    println!(
        "{}",
        json!({"size":report.size,"checked":report.frames.len(),"adapter":report.adapter,"renderer":report.renderer,
        "directory_sha256":report.directory_sha256,"scene":scene.summary()?})
    );
    Ok(())
}

pub fn retake(
    pack: &str,
    from: &Path,
    dir: &Path,
    override_scene: Option<&Path>,
    backend: Selection,
    exact: bool,
) -> Result<()> {
    let (before, original) = Report::read(from)?;
    if exact {
        exact::require_split(before.renderer.as_ref().unwrap_or(&Value::Null))
            .context("Reference capture")?;
    }
    let backend = if backend.indirect.is_none() && before.indirect()? {
        backend.with_draws(Some(true))?
    } else {
        backend
    };
    let backend = if backend.split_particles.is_none() && before.split_particles()? {
        backend.with_particle_blend(Some(true))?
    } else {
        backend
    };
    let mut backend = if backend.temporal.is_none() && before.history()? {
        backend.with_history(Some(true))?
    } else {
        backend
    };
    let scene = match override_scene {
        Some(_) => Scene::read(override_scene)?,
        None => original.clone(),
    };
    let archive = Pack::open(Path::new(pack))?;
    ensure!(
        archive.digest == before.directory_sha256,
        "Changed forest pack"
    );
    let site = load_archive(scene, archive, Some(&mut backend))?;
    let plan = before.plan.clone();
    render(
        site,
        plan,
        before.size,
        dir,
        Some((from, &before, &original)),
        backend,
        exact,
    )
}

pub fn render(
    site: Arc<Site>,
    plan: Plan,
    size: [u32; 2],
    dir: &Path,
    before: Option<(&Path, &Report, &Scene)>,
    backend: Selection,
    exact: bool,
) -> Result<()> {
    plan.check_history(backend.temporal.unwrap_or(false))?;
    let mut frames = plan.schedule(&site.scene, size)?;
    if let Some((_, old, _)) = before {
        same_schedule(&old.frames, &frames)?;
    }
    ensure!(!dir.try_exists()?, "Choose a new capture directory");
    let streaming = frames.windows(2).any(|pair| pair[0].lens != pair[1].lens);
    let first = frames.first().context("Empty capture schedule")?;
    let initial = site.view(&first.camera, first.tick)?;
    let gpu = Client::camera(&geometry(&site, backend, streaming, initial), size, false)?;
    let renderer = gpu.comparison();
    if exact {
        exact::require_split(&renderer).context("Current capture")?;
    }
    fs::create_dir(dir)?;
    save(&dir.join("scene.json"), &site.scene.text()?)?;
    let look = look::save(dir, false, false)?;
    let mut differences = vec![];
    let mut changed = 0usize;
    for (i, item) in frames.iter_mut().enumerate() {
        let shot = site.view(&item.camera, item.tick)?;
        let lens = shot.lens(gpu.aspect())?;
        let moving = animate(&site, item.tick, shot.focus());
        let rgba = gpu.pixels(&frame(&moving, lens, item.tick))?;
        capture::png_at(&dir.join(&item.file), &rgba, size)?;
        item.pixels = capture::digest(&rgba);
        if let Some((from, old, _)) = before {
            let reference = row(from, &old.frames[i], size)?;
            let (_, mean, over) = capture::errors(&reference, &rgba, true);
            if reference != rgba {
                changed += 1;
            }
            differences.push(
                json!({"file":item.file,"mean_absolute_rgb":mean,"fraction_over_24":over,
                "before":old.frames[i].pixels,"after":item.pixels}),
            );
        }
    }
    let report = Report {
        version: 1,
        size,
        plan,
        scene_sha256: site.scene.digest()?,
        directory_sha256: site.pack.digest.clone(),
        binary: capture::digest(&fs::read(std::env::current_exe()?)?),
        shader: capture::digest(woodland::SOURCE.as_bytes()),
        adapter: gpu.name().to_owned(),
        renderer: Some(renderer),
        look,
        frames,
    };
    let mut result = json!({"gpu":report.adapter, "renderer":report.renderer, "size":size,"frames":report.frames.len(),"last_frame":gpu.page_stats()});
    if let Some((from, previous, source)) = before {
        let style = look::Bundle::open(from)?.diff(&look::Bundle::open(dir)?)?;
        let comparison = json!({"version":1,"look":style["changes"],"scene":source.changes(&site.scene)?,
            "changed_frames":changed,"frames":differences,"same_adapter":previous.adapter==report.adapter,
            "same_renderer":previous.renderer.as_ref().map(|r|Some(r)==report.renderer.as_ref()),
            "same_shader":previous.shader==report.shader,"same_binary":previous.binary==report.binary});
        save(
            &dir.join("retake.json"),
            &(serde_json::to_string_pretty(&comparison)? + "\n"),
        )?;
        result["changed_frames"] = json!(changed);
    }
    save(
        &dir.join("REPORT.md"),
        &report.markdown(before.map(|_| changed)),
    )?;
    save(
        &dir.join("creek.json"),
        &(serde_json::to_string_pretty(&report)? + "\n"),
    )?;
    println!("{result}");
    ensure!(
        !exact || changed == 0,
        "Exact retake differs in {changed} frames. See retake.json"
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limit_frame_work_and_check_lenses_before_creating_any_files() {
        let scene = Scene::read(None).unwrap();
        let hd = [1280, 720];
        let clip = |first, count, stride| Plan::Clip {
            first,
            count,
            stride,
            camera: "walk".into(),
        };
        assert!(clip(0, 2, 1).check_history(true).is_ok());
        assert!(clip(0, 2, 4).check_history(true).is_ok());
        assert!(clip(0, 2, 5).check_history(true).is_err());
        assert!(clip(0, 1, 1).check_history(true).is_err());
        assert!(Plan::Album { tick: 1 }.check_history(true).is_err());
        let jobs = |first, count, stride| clip(first, count, stride).schedule(&scene, hd);
        for args in [
            (0, 0, 1),
            (0, 1801, 1),
            (0, 1, 0),
            (0, 2, 601),
            (u32::MAX, 2, 2),
            (scene.end(), 2, 1),
        ] {
            assert!(jobs(args.0, args.1, args.2).is_err());
        }
        assert!(clip(0, 1800, 1).schedule(&scene, [2560, 1440]).is_err());
        assert!(clip(0, 388, 1).schedule(&scene, [3840, 2160]).is_ok());
        assert!(clip(0, 389, 1).schedule(&scene, [3840, 2160]).is_err());
        assert!(clip(0, 1, 1).schedule(&scene, [64, 64]).is_err());
        assert!(
            Plan::Shot {
                camera: "../outside".into(),
                tick: 0
            }
            .schedule(&scene, hd)
            .is_err()
        );
        let frames = jobs(17, 7, 3).unwrap();
        assert_eq!(
            (frames[6].tick, frames[6].file.as_str()),
            (35, "frame-0006.png")
        );
        let mut edited = jobs(17, 7, 3).unwrap();
        same_schedule(&frames, &edited).unwrap();
        edited[1].lens["eye"][0] = json!(500.);
        assert!(same_schedule(&frames, &edited).is_err());
        let mut moved = jobs(17, 7, 3).unwrap();
        moved[0].file = "../bad.png".to_string();
        assert!(same_schedule(&frames, &moved).is_err());
    }
    #[test]
    fn retake_requires_known_native_modes() -> Result<()> {
        let mut r = Report {
            version: 1,
            size: [1280, 720],
            plan: Plan::Album { tick: 0 },
            scene_sha256: String::new(),
            directory_sha256: String::new(),
            binary: String::new(),
            shader: String::new(),
            adapter: String::new(),
            renderer: None,
            look: Value::Null,
            frames: vec![],
        };
        assert!(!r.indirect()?);
        assert!(!r.split_particles()?);
        r.renderer = Some(
            json!({"implementation":"taktvale-d3d12","particle_blend":"split-4x-v1","draws":"indirect-v1","temporal":"wind-v1"}),
        );
        assert!(r.split_particles()? && r.indirect()? && r.history()?);
        for invalid in [
            json!({"particle_blend":"split-4x-v1"}),
            json!({"implementation":"wgpu","particle_blend":"split-4x-v1"}),
            json!({"implementation":"taktvale-d3d12","particle_blend":"split-4x-v2"}),
            json!({"implementation":"taktvale-d3d12","particle_blend":null}),
        ] {
            r.renderer = Some(invalid);
            assert!(r.split_particles().is_err());
        }
        r.renderer = Some(json!({"implementation":"taktvale-d3d12"}));
        assert!(!r.split_particles()?);
        assert!(!r.indirect()?);
        r.renderer = Some(json!({"implementation":"taktvale-d3d12","draws":"indirect-v1"}));
        assert!(r.indirect()?);
        for invalid in [
            json!({"draws":"indirect-v1"}),
            json!({"implementation":"wgpu","draws":"indirect-v1"}),
            json!({"implementation":"taktvale-d3d12","draws":"indirect-v2"}),
            json!({"implementation":"taktvale-d3d12","draws":null}),
        ] {
            r.renderer = Some(invalid);
            assert!(r.indirect().is_err());
        }
        Ok(())
    }
    #[test]
    fn report_samples_the_recorded_endpoints_including_a_one_frame_clip() {
        let s = Scene::read(None).unwrap();
        for count in [1, 4, 5, 7, 154] {
            let plan = Plan::Clip {
                camera: "walk".into(),
                first: 0,
                count,
                stride: 3,
            };
            let size = [1280, 720];
            let frames = plan.schedule(&s, size).unwrap();
            let r = Report {
                version: 1,
                size,
                plan,
                scene_sha256: String::new(),
                directory_sha256: String::new(),
                binary: String::new(),
                shader: String::new(),
                adapter: String::new(),
                renderer: None,
                look: Value::Null,
                frames,
            };
            let doc = r.markdown(Some(0));
            assert!(doc.contains("retake.json"));
            assert!(doc.contains("(frame-0000.png)"));
            assert!(doc.contains(&format!("(frame-{:04}.png)", count - 1)));
            assert_eq!(doc.matches("![walk]").count(), count.min(5) as usize);
        }
    }
}
