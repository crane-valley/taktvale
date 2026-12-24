use super::*;
use crate::{
    capture,
    director::{self, Anchors, Plan as CameraPlan},
    gpu::{H, W},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;

const DEFAULTS: [(&str, View); 2] = [("orbit", View::Orbit), ("map", View::Fixed)];

use super::places::anchors;
fn takes(g: &mut Village, plan: Option<&CameraPlan>, a: &Anchors) -> Result<Vec<director::Take>> {
    director::takes(plan, a, &DEFAULTS, |view| {
        g.camera.view = view;
        g.lens(W as f32 / H as f32)
    })
}
fn save(
    mut g: Village,
    path: &Path,
    plan: Option<CameraPlan>,
    input: Option<Plan>,
    session: Option<Value>,
) -> Result<()> {
    let plan = plan.as_ref();
    let a = anchors(&g.world);
    let views = takes(&mut g, plan, &a)?;
    let size = plan.map_or([W, H], CameraPlan::size);
    g.inspecting = true;
    g.terrain.cutaway = plan.is_none();
    #[cfg(not(alder_standalone))]
    let gpu = pollster::block_on(Gpu::camera(&g.terrain, size))?;
    #[cfg(alder_standalone)]
    let gpu = Gpu::start(None, &g.terrain, size, g.opening.take())?.0;
    fs::create_dir(path).context("Choose a new capture directory")?;
    g.paused = true;
    g.frames = (g.world.tick() % 216000) as u32;
    let state = g.world.digest();
    #[cfg(not(alder_standalone))]
    let adapter = json!({"name":gpu.info.name,"driver":gpu.info.driver,"version":gpu.info.driver_info,"backend":format!("{:?}",gpu.info.backend)});
    #[cfg(alder_standalone)]
    let adapter = &gpu.info;
    let mut v = json!({"version":1,"size":size,"cursor":g.count,"plan":input,
        "world":g.world.view(),"characters":crate::rig::identity(),"presentation":crate::lighting::get().record(),"water":gpu.water_view(),
        "adapter":adapter,
        "binary":format!("{:x}",Sha256::digest(fs::read(std::env::current_exe()?)?)),
        "shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes()))});
    #[cfg(alder_standalone)]
    {
        v["presentation"]["cutaway"] = json!(g.terrain.cutaway);
    }
    if let Some(position) = session {
        v["session"] = position;
    }
    if let Some(p) = plan {
        p.attach(&mut v, &a);
    }
    for take in views {
        if let Some(view) = take.view {
            g.camera.view = view;
        }
        let label = &take.label;
        v["cameras"][label] = take.lens.record();
        for &(name, mode) in capture::modes(plan) {
            let markers = plan.map_or(!crate::lighting::get().clean, |p| p.markers);
            let bytes = g.frame(mode, take.lens, markers, plan.is_none(), |frame| {
                gpu.pixels(frame)
            })?;
            if let Some(view) = gpu.stream_view().as_object() {
                v["geometry"][label] = json!(view);
            }
            let file = format!("{label}-{name}.png");
            capture::png_at(&path.join(&file), &bytes, size)?;
            v["images"][file] = json!(format!("{:x}", Sha256::digest(bytes)));
        }
    }
    #[cfg(alder_standalone)]
    gpu.finish()?;
    ensure!(
        state == g.world.digest(),
        "Display changed the settlement state"
    );
    let mut f = File::create_new(path.join("capture.json"))?;
    writeln!(f, "{v}")?;
    println!(
        "{}",
        json!({"cursor":g.count,"state":state,"tick":g.world.tick(),"images":v["images"]})
    );
    Ok(())
}
fn check(path: &Path) -> Result<Value> {
    let v = capture::manifest(path)?;
    ensure!(
        !v["plan"].is_null(),
        "Use a plan capture for a replay comparison"
    );
    let plan = Plan::read(&serde_json::to_vec(&v["plan"])?).map_err(anyhow::Error::msg)?;
    let count = v["cursor"].as_u64().context("Missing input count")?;
    let world = simulate(&plan, usize::try_from(count)?)?;
    ensure!(world.view() == v["world"], "Settlement differs from replay");
    let mut g = Village::with_terrain(world, count, Mesh::default());
    let a = anchors(&g.world);
    let camera = CameraPlan::load(&v)?;
    let views = takes(&mut g, camera.as_ref(), &a)?;
    director::verify(&v, &a, &views)?;
    Ok(v)
}
fn compare(a: &Path, b: &Path, portable: bool) -> Result<()> {
    let (x, y) = (check(a)?, check(b)?);
    ensure!(
        x["cursor"] == y["cursor"] && x["plan"] == y["plan"] && x["world"] == y["world"],
        "Different settlement, history or cursor"
    );
    capture::compare_frames(a, b, &x, &y, portable, &DEFAULTS)
}

fn from_plan(stop: &str, path: &str, shots: Option<&str>, rest: &[String]) -> Result<()> {
    let plan = plan(rest)?;
    #[cfg(not(alder_standalone))]
    let n = stop.parse()?;
    #[cfg(alder_standalone)]
    let n = crate::project::boundary(stop, &plan)?;
    let shots = shots.map(|s| CameraPlan::read(Path::new(s))).transpose()?;
    save(
        Village::replay(&plan, n, false)?,
        Path::new(path),
        shots,
        Some(plan),
        None,
    )
}
#[cfg(not(alder_standalone))]
fn benchmark(count: usize, rest: &[String]) -> Result<()> {
    use std::time::Instant;
    ensure!(
        (12..=1800).contains(&count),
        "Measure 12 through 1800 frames"
    );
    let p = plan(rest)?;
    let world = simulate(&p, p.inputs.len())?;
    let digest = world.digest();
    let mut g = Village::new(world, p.inputs.len() as u64)?;
    let gpu = pollster::block_on(Gpu::new(None, &g.terrain))?;
    let target = gpu.benchmark_target();
    const WARMUP: usize = 12;
    let mut frame_ns = vec![];
    let mut wait_ns = vec![];
    let mut count_moving = 0;
    let initial = g.camera.azimuth;
    for i in 0..WARMUP + count {
        g.frames = i as u32;
        g.camera.azimuth =
            initial + std::f32::consts::TAU * (i.saturating_sub(WARMUP) as f32 / count as f32);
        let start = Instant::now();
        let draw = g.frame(
            Mode::Colour,
            g.lens(W as f32 / H as f32),
            !crate::lighting::get().clean,
            true,
            |f| {
                count_moving = count_moving.max(gpu.studio.count(f.moving) / 3);
                let submit = Instant::now();
                gpu.profile(f, &target, false)?;
                Ok(submit.elapsed())
            },
        )?;
        if i >= WARMUP {
            frame_ns.push(start.elapsed().as_nanos() as u64);
            wait_ns.push(draw.as_nanos() as u64);
        }
    }
    ensure!(digest == g.world.digest(), "Benchmark changed world");
    println!(
        "{}",
        json!({"version":1,"state":digest,"presentation":crate::lighting::get().record(),"water":gpu.water_view(),"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "size":[W,H],"warmup":WARMUP,"count":count,"static_triangles":g.terrain.count()/3,
        "peak_moving_triangles":count_moving,"character_buffers":gpu.studio.memory(),"field_bytes":gpu.field_bytes(),"stream":gpu.stream_stats(),
        "frame_ns":crate::gpu::distribution(frame_ns),"submit_and_wait_ns":crate::gpu::distribution(wait_ns)})
    );
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    match args {
        #[cfg(not(alder_standalone))]
        [op, count, rest @ ..] if op == "bench" => benchmark(count.parse()?, rest),
        [op, count, path, rest @ ..] if op == "capture" => from_plan(count, path, None, rest),
        [op, count, shots, path, rest @ ..] if op == "shots" => {
            from_plan(count, path, Some(shots), rest)
        }
        #[cfg(alder_standalone)]
        [op, addr, path, rest @ ..] if op == "live" && rest.len() <= 1 => {
            let cameras = rest
                .first()
                .map(|s| CameraPlan::read(Path::new(s)))
                .transpose()?;
            let snapshot = crate::online::observe(addr)?;
            let position = json!({"ordinal":snapshot.revision(),"tip":snapshot.tip()});
            save(
                Village::new(snapshot.camp().clone(), snapshot.cursor())?,
                Path::new(path),
                cameras,
                None,
                Some(position),
            )
        }
        [op, root, path, rest @ ..] if op == "saved" && rest.len() <= 1 => {
            let s = Store::open(Path::new(root))?;
            let world = s.camp().clone();
            let count = s.cursor();
            drop(s);
            save(
                Village::new(world, count)?,
                Path::new(path),
                rest.first()
                    .map(|s| CameraPlan::read(Path::new(s)))
                    .transpose()?,
                None,
                None,
            )
        }
        [op, a, b] if op == "compare" => compare(Path::new(a), Path::new(b), false),
        [op, flag, a, b] if op == "compare" && flag == "--portable" => {
            compare(Path::new(a), Path::new(b), true)
        }
        #[cfg(alder_standalone)]
        _ => bail!("{}", crate::project::USAGE),
        #[cfg(not(alder_standalone))]
        _ => bail!(
            "Expected camp fair, play|demo [PLAN], smoke, bench FRAMES [PLAN], record NEW_FILE [PLAN], new NEW_DIR [PLAN], resume WORLD, capture COUNT OUT [PLAN], shots COUNT CAMERAS OUT [PLAN], saved WORLD OUT [CAMERAS] or compare [--portable] A B"
        ),
    }
}
