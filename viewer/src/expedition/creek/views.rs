//! Place two independent observers in the same small forest at different world coordinates.
use super::{Scene, ground::Ground, scene::Shot, trail};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

mod evidence;
pub(super) use evidence::verify;
#[cfg(fir_creek_standalone)]
mod render;
#[cfg(fir_creek_standalone)]
pub(super) use render::capture_pair;
#[cfg(test)]
mod tests;

const GRID: i64 = 4096;
const CELL: i64 = 64 * GRID;
const LIMIT: i64 = (1_i64 << 31) * CELL;
const MAX_FRAMES: usize = 16;
type Units = [i64; 3];

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Origin {
    Site,
    Eye,
    Region,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Step {
    tick: u32,
    origin: Origin,
    offset: [i32; 3],
    cut: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct View {
    anchor: Units,
    camera: String,
    frames: Vec<Step>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    views: [View; 2],
}

// Only the small displacement is ever converted to floating point. Keep the
// sub-grid part separate even when the origin moves by an entire region.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
struct Point {
    grid: Units,
    residual: [f64; 3],
}

impl Point {
    fn new(anchor: Units, local: [f32; 3], offset: [i32; 3]) -> Self {
        let at = local.map(|v| f64::from(v) * GRID as f64);
        Self {
            grid: std::array::from_fn(|i| anchor[i] + i64::from(offset[i]) + at[i].round() as i64),
            residual: at.map(|v| v - v.round()),
        }
    }

    fn region(self) -> Units {
        std::array::from_fn(|i| {
            let floor = self.grid[i] - i64::from(self.residual[i] < 0.);
            floor.div_euclid(CELL)
        })
    }

    fn relative(self, origin: Units) -> Self {
        Self {
            grid: std::array::from_fn(|i| self.grid[i] - origin[i]),
            residual: self.residual,
        }
    }

    fn local(self, origin: Units, site: Units) -> [f32; 3] {
        std::array::from_fn(|i| {
            let d = (origin[i] - site[i]) + self.grid[i];
            ((d as f64 + self.residual[i]) / GRID as f64) as f32
        })
    }
}

#[derive(Debug, Serialize)]
struct Snapshot {
    origin: Units,
    eye: Point,
    aim: Point,
}

impl Snapshot {
    fn encode(eye: Point, aim: Point, site: Units, mode: Origin) -> Self {
        let origin = match mode {
            Origin::Site => site,
            Origin::Eye => eye.grid,
            Origin::Region => eye.region().map(|v| v * CELL),
        };
        Self {
            origin,
            eye: eye.relative(origin),
            aim: aim.relative(origin),
        }
    }

    fn resolve(&self, site: Units, lens: Shot) -> Shot {
        Shot {
            eye: self.eye.local(self.origin, site),
            aim: self.aim.local(self.origin, site),
            ..lens
        }
    }
}

#[derive(Debug, Serialize)]
struct Frame {
    tick: u32,
    cut: bool,
    eye_region: Units,
    eye: Point,
    aim: Point,
    snapshot: Snapshot,
    reference: Shot,
    resolved: Shot,
}

fn aimed(scene: &Scene, camera: &str, tick: u32) -> Result<Shot> {
    ensure!(tick <= 1_000_000, "Tick out of range");
    if camera == "walk" {
        ensure!(tick <= scene.end(), "Walk ends at tick {}", scene.end());
        Ok(trail::route(scene, Ground::new(scene), tick))
    } else {
        scene
            .cameras
            .get(camera)
            .copied()
            .context("Unknown observer camera")
    }
}

impl View {
    fn frame(&self, scene: &Scene, step: Step) -> Result<Frame> {
        let anchor = self.anchor;
        let lens = aimed(scene, &self.camera, step.tick)?;
        let shift = |point: [f32; 3]| {
            std::array::from_fn(|i| {
                (f64::from(point[i]) + f64::from(step.offset[i]) / GRID as f64) as f32
            })
        };
        let reference = Shot {
            eye: shift(lens.eye),
            aim: shift(lens.aim),
            ..lens
        };
        let [x, y, z] = reference.eye;
        ensure!(
            x.abs() <= 24.
                && z.abs() <= 24.
                && (0.12..=22.).contains(&y)
                && reference.aim.iter().all(|v| v.abs() <= 64.),
            "Observer offset moves the camera outside Fir Creek"
        );
        reference.lens(16. / 9.)?;
        let eye = Point::new(anchor, lens.eye, step.offset);
        let aim = Point::new(anchor, lens.aim, step.offset);
        let snapshot = Snapshot::encode(eye, aim, anchor, step.origin);
        let resolved = snapshot.resolve(anchor, lens);
        ensure!(
            reference.eye == resolved.eye && reference.aim == resolved.aim,
            "Camera conversion drift"
        );
        Ok(Frame {
            tick: step.tick,
            cut: step.cut,
            eye_region: eye.region(),
            eye,
            aim,
            snapshot,
            reference,
            resolved,
        })
    }

    fn resolve(&self, scene: &Scene) -> Result<Vec<Frame>> {
        // Reserve two regions in every direction for the bounded local scene.
        ensure!(
            self.anchor
                .iter()
                .all(|q| (-LIMIT + 2 * CELL..LIMIT - 2 * CELL).contains(q)),
            "Site anchor needs two clear regions on all axes"
        );
        self.frames
            .iter()
            .enumerate()
            .map(|(i, &step)| {
                self.frame(scene, step)
                    .with_context(|| format!("Frame {i}"))
            })
            .collect()
    }
}

fn example_view(scene: &Scene, camera: &str, lane: usize, ticks: [u32; 6]) -> Result<View> {
    use Origin::{Eye, Region, Site};
    let base = aimed(scene, camera, ticks[0])?;
    let corner = if lane == 0 {
        -LIMIT + 4 * CELL
    } else {
        LIMIT - 4 * CELL
    };
    // Prefer moving across the original pose. At a camera limit put
    // the seam slightly inside the allowed range or try the other axis.
    for axis in if lane == 0 { [2, 0] } else { [0, 2] } {
        for center in [0, -64, 64] {
            let mut anchor = [corner, 0, corner];
            anchor[axis] -=
                (f64::from(base.eye[axis]) * GRID as f64).round() as i64 + i64::from(center);
            let frames = [Region, Region, Eye, Site, Region, Region]
                .into_iter()
                .enumerate()
                .map(|(i, origin)| {
                    let mut offset = [0; 3];
                    offset[axis] = center + if i == 0 { -64 } else { 64 };
                    Step {
                        tick: ticks[i],
                        offset,
                        origin,
                        cut: lane == 0 && i == 4,
                    }
                })
                .collect();
            let candidate = View {
                anchor,
                camera: camera.into(),
                frames,
            };
            if candidate.resolve(scene).is_ok() {
                return Ok(candidate);
            }
        }
    }
    anyhow::bail!("Make room for the observer step on camera {camera}")
}

impl Plan {
    fn read(file: &Path) -> Result<Self> {
        let bytes = crate::look::read_regular(file, 32768)?;
        let plan: Self = serde_json::from_slice(&bytes)?;
        ensure!(
            serde_json::from_slice::<Value>(&bytes)? == json!(plan),
            "Use named view fields"
        );
        Ok(plan)
    }

    fn resolve(&self, scene: &Scene) -> Result<[Vec<Frame>; 2]> {
        ensure!(self.version == 1, "Expected observer plan version 1");
        let [a, b] = &self.views;
        ensure!(
            (1..=MAX_FRAMES).contains(&a.frames.len()) && a.frames.len() == b.frames.len(),
            "Use two equal tracks with 1 to {MAX_FRAMES} frames"
        );
        Ok([
            a.resolve(scene).context("View A")?,
            b.resolve(scene).context("View B")?,
        ])
    }

    fn example(scene: &Scene) -> Result<Self> {
        let fixed = if scene.cameras.contains_key("camp") {
            "camp"
        } else {
            scene.cameras.keys().next().context("Missing camera")?
        };
        let t = (scene.end() / 2).max(1);
        let plan = Self {
            version: 1,
            views: [
                example_view(scene, "walk", 0, [t, t, t, t, t - 1, t])?,
                example_view(scene, fixed, 1, [t, t, t, t, t + 1, t + 2])?,
            ],
        };
        plan.resolve(scene)?;
        Ok(plan)
    }
}

pub(super) fn example(scene: &Scene) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&Plan::example(scene)?)?);
    Ok(())
}

pub(super) fn inspect(scene: &Scene, file: &Path) -> Result<()> {
    let plan = Plan::read(file)?;
    let frames = plan.resolve(scene)?;
    println!(
        "{}",
        json!({"version":1,"scene_sha256":scene.digest()?,"plan":plan,"frames":frames})
    );
    Ok(())
}
