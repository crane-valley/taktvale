use super::*;
mod audit;
mod follow;
use crate::{
    capture,
    director::{Anchors, Shot},
    gpu, lighting,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, time::Instant};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    tick: u32,
    shot: Shot,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Album {
    version: u8,
    height: u32,
    cues: Vec<Cue>,
}
impl Album {
    fn read(path: &Path) -> Result<Self> {
        let mut bytes = vec![];
        File::open(path)?.take(16385).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 16384, "Album plan exceeds 16 KiB");
        let p: Self = serde_json::from_slice(&bytes)?;
        let raw: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            raw["cues"].as_array().is_some_and(|c| c
                .iter()
                .all(|v| v["shot"]["eye"].is_object() && v["shot"]["target"].is_object())),
            "Use objects for the shot and its camera points"
        );
        p.validate()?;
        Ok(p)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.cues.windows(2).all(|w| w[0].tick <= w[1].tick),
            "Order the shots by tick"
        );
        crate::director::Plan {
            version: self.version,
            height: self.height,
            markers: false,
            diagnostics: false,
            shots: self.cues.iter().map(|c| c.shot.clone()).collect(),
        }
        .checked()?;
        Ok(())
    }
    fn size(&self) -> [u32; 2] {
        [self.height / 9 * 16, self.height]
    }
}
fn species(kind: Kind) -> &'static str {
    match kind {
        Kind::Traveller => "traveler",
        Kind::Hart => "hart",
        Kind::Hare => "hare",
        Kind::Boar => "boar",
    }
}
fn anchors(chart: Chart, observer: Coord, actors: &[Actor]) -> (Anchors, Value) {
    let mut rows = actors.iter().collect::<Vec<_>>();
    let distance = |a: &Actor| {
        let d = |j: usize| i64::from(a.at[j]) - i64::from(observer[j]);
        d(0).pow(2) + d(1).pow(2)
    };
    rows.sort_by_key(|a| (distance(a), a.body.id));
    let mut anchors = Anchors::from([
        ("feet".into(), chart.feet(observer)),
        ("traveler".into(), chart.feet(observer) + Y * 1.13),
    ]);
    let mut best = serde_json::Map::new();
    for a in rows {
        let kind = species(a.body.kind);
        let p = chart.feet(a.at) + Y * height(a.body.kind);
        anchors.insert(format!("id-{}", a.body.id), p);
        if a.body.kind == Kind::Traveller {
            continue;
        }
        if !best.contains_key(kind) {
            anchors.insert(kind.into(), p);
            best.insert(
                kind.into(),
                json!({"id":a.body.id,"at":a.at,"heading":a.body.heading,
                "motion":a.body.motion,"distance_units_squared":distance(a)}),
            );
        }
    }
    (anchors, Value::Object(best))
}
fn scout(p: Plan, slot: u8, t: u32) -> Result<()> {
    p.budget(t).map_err(|e| anyhow!(e))?;
    let mut w = World::new(p.clone()).map_err(|e| anyhow!(e))?;
    let origin = w.position(slot).context("Unknown traveler")?;
    let chart = Chart::new(origin, p.seed);
    w.advance_to(t).map_err(|e| anyhow!(e))?;
    let at = w.position(slot).unwrap();
    let view = Snapshot::sample(&w, slot).map_err(|e| anyhow!(e))?;
    let (_, nearest) = anchors(chart, at, view.actors());
    println!(
        "{}",
        json!({"version":1,"slot":slot,"tick":t,"at":at,"region":wilds::region(at),
        "count":view.actors().len(),"nearest":nearest,"state":w.digest()})
    );
    Ok(())
}

fn example() -> Value {
    let q = |name: &str, tick: u32, anchor: &str, eye: [f64; 3], target: [f64; 3], fov: f64| {
        json!({
        "tick":tick,"shot":{"name":name,"eye":{"anchor":anchor,"offset":eye},
        "target":{"anchor":anchor,"offset":target},"fov_y":fov,"roll":0.}})
    };
    json!({"version":1,"height":720,"cues":[
        q("headwaters",0,"traveler",[-5.9,1.3,2.4],[7.,0.7,-1.8],43.),
        q("lantern",38,"traveler",[4.2,1.7,-4.],[-0.6,0.,0.],47.),
        q("gate",111,"traveler",[-4.2,1.52,4.1],[2.3,0.6,-1.42],57.),
        q("flight",138,"id-2148008960",[2.52,0.74,-5.9],[-0.72,0.24,0.12],43.),
        q("hart",205,"id-2148008960",[4.9,0.45,4.8],[0.,0.37,0.],33.)
    ]})
}

fn put(path: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut file = File::create_new(path.join(name))?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}
fn resolve(cue: &Cue, chart: Chart, at: Coord, actors: &[Actor]) -> Result<(Lens, Value)> {
    let (a, nearest) = anchors(chart, at, actors);
    let lens = cue.shot.lens(&a)?;
    let focus = chart.feet(at);
    ensure!(
        (lens.eye - focus).length() <= 44.
            && (cue.shot.target.resolve(&a)? - focus).length() <= 52.,
        "Keep each shot near the observed traveler"
    );
    Ok((lens, nearest))
}

fn subject(cue: &Cue, actors: &[Actor], nearest: &Value, observer: u64) -> Value {
    let target = &cue.shot.target.anchor;
    let id = if matches!(target.as_str(), "traveler" | "feet") {
        Some(observer)
    } else if let Some(id) = target.strip_prefix("id-") {
        id.parse().ok()
    } else {
        nearest[target]["id"].as_u64()
    };
    let a = actors
        .iter()
        .find(|a| Some(a.body.id) == id)
        .expect("checked camera anchor");
    json!({"id":a.body.id,"kind":species(a.body.kind),"at":a.at,"motion":a.body.motion,"heading":a.body.heading})
}

fn render(p: Plan, slot: u8, script: Album, path: &Path) -> Result<()> {
    ensure!(!path.try_exists()?, "Choose a new album directory");
    p.budget(script.cues.last().unwrap().tick)
        .map_err(|e| anyhow!(e))?;
    let mut w = World::new(p.clone()).map_err(|e| anyhow!(e))?;
    let chart = Chart::new(w.position(slot).context("Unknown traveler")?, p.seed);
    let size = script.size();
    let mut takes = vec![];
    for cue in &script.cues {
        w.advance_to(cue.tick).map_err(|e| anyhow!(e))?;
        let at = w.position(slot).unwrap();
        let actors = Snapshot::sample(&w, slot)
            .map_err(|e| anyhow!(e))?
            .into_actors();
        let (lens, nearest) = resolve(cue, chart, at, &actors)?;
        takes.push((lens, actors, nearest, w.digest(), at));
    }
    drop(w);
    let mut walk = Walk::new(p.clone(), slot, false)?;
    let gpu = pollster::block_on(Gpu::camera(&walk.sky, size))?;
    fs::create_dir(path)?;
    let mut frames = vec![];
    let mut report = format!(
        "# Ridgewater field notes\n\nTraveler {} · {} × {} · {} views\n\n[Lighting](look.json) · [Wind](wind.json) · [Ground cover](cover.json) · [Trees](trees.json)\n",
        slot + 1,
        size[0],
        size[1],
        takes.len()
    );
    for (cue, (lens, actors, nearest, state, at)) in script.cues.iter().zip(takes) {
        walk.advance(cue.tick)?;
        ensure!(
            walk.game.at() == at && walk.game.actors() == actors,
            "Route replay drift"
        );
        let image = walk.frame(lens, &actors, false, |f| gpu.pixels(f))?;
        let name = &cue.shot.name;
        let file = format!("shot-{name}.png");
        capture::png_at(&path.join(&file), &image, size)?;
        let [x, z] = wilds::region(at);
        report.push_str(&format!("\n## {name}\n\nTick {} · Region ({x}, {z}) · {} actors in the neighborhood\n\n![{name}]({file})\n",cue.tick,actors.len()));
        let subject = subject(cue, &actors, &nearest, walk.game.observer());
        report.push_str(&format!(
            "\nCamera target · {} #{} · {}\n\nClosest wildlife by species\n",
            subject["kind"].as_str().unwrap(),
            subject["id"],
            subject["motion"].as_str().unwrap()
        ));
        for (animal, detail) in nearest.as_object().unwrap() {
            let units = detail["distance_units_squared"].as_u64().unwrap().isqrt();
            let dm = (units * 10 + 2048) / 4096;
            report.push_str(&format!(
                "\n- {animal} #{} · {} · {}.{} m away",
                detail["id"],
                detail["motion"].as_str().unwrap(),
                dm / 10,
                dm % 10
            ));
        }
        report.push('\n');
        frames.push(json!({"name":name,"tick":cue.tick,"at":at,"state":state,"nearest":nearest,"subject":subject,"lens":lens.record(),
            "actors":actors.len(),"pixels":capture::digest(&image),"gpu":gpu.page_stats(),"terrain":walk.terrain.borrow().stats()}));
    }
    let lighting = crate::look::save(path, false, false)?;
    let result = json!({"version":1,"world":p,"slot":slot,"album":script,"frames":frames,
        "lighting":lighting,"water":gpu.water_view(),"adapter":gpu.info.name,
        "binary":capture::digest(&fs::read(std::env::current_exe()?)?),
        "shader":capture::digest(gpu::SOURCE.as_bytes()),"models":crate::rig::identity()});
    put(path, "world.json", &serde_json::to_vec(&p)?)?;
    put(path, "album.json", &serde_json::to_vec_pretty(&script)?)?;
    put(path, "REPORT.md", report.as_bytes())?;
    // A valid multi-traveler world can exceed the audit limit when pretty-printed.
    put(path, "manifest.json", &serde_json::to_vec(&result)?)?;
    println!(
        "{}",
        json!({"shots":frames.len(),"pages":gpu.page_stats(),"terrain":walk.terrain.borrow().stats(),"report":"REPORT.md"})
    );
    Ok(())
}

pub(crate) fn retake(root: &Path, dir: &Path) -> Result<crate::look::Original> {
    let (data, album) = audit::load(root)?;
    let slot = serde_json::from_value::<u8>(data["slot"].clone())?;
    let world = Plan::read(&serde_json::to_vec(&data["world"])?).map_err(anyhow::Error::msg)?;
    let original = crate::look::Original::report(
        root,
        data,
        album.size(),
        album
            .cues
            .iter()
            .map(|v| format!("shot-{}.png", v.shot.name))
            .collect(),
    )?;
    render(world, slot, album, dir)?;
    Ok(original)
}
fn bench(p: Plan, slot: u8, frames: u32) -> Result<()> {
    ensure!(
        (12..=1800).contains(&frames),
        "Use 12 to 1800 measured frames"
    );
    p.budget(p.ticks).map_err(|e| anyhow!(e))?;
    let mut g = Walk::new(p, slot, false)?;
    let gpu = pollster::block_on(Gpu::new(None, &g.sky))?;
    let target = gpu.benchmark_target();
    let mut times = vec![];
    let mut submits = vec![];
    let mut drops = vec![];
    let mut initial = Value::Null;
    let mut writes = 0;
    let mut transitions = 0;
    for i in 0..frames + 12 {
        let measured = i >= 12;
        let begin = Instant::now();
        if measured {
            g.advance((i - 11) * g.limit / frames)?;
        }
        let actors = g.game.actors();
        let elapsed = g.frame(g.lens(16. / 9., &actors), &actors, false, |f| {
            let submit = Instant::now();
            gpu.profile(f, &target, false)?;
            Ok(submit.elapsed().as_nanos() as u64)
        })?;
        let ns = begin.elapsed().as_nanos() as u64;
        let pages = gpu.page_stats();
        let n = pages["uploads"].as_u64().unwrap();
        let changed = pages["changes"].as_u64().unwrap();
        if measured {
            times.push(ns);
            submits.push(elapsed);
            if changed != transitions {
                drops.push(json!({"tick":g.game.tick(),"ns":ns,"uploads":n-writes}));
            }
        } else {
            initial = pages;
        }
        writes = n;
        transitions = changed;
    }
    let Journey::Replay(w, _) = &g.game else {
        unreachable!()
    };
    let mut presentation = lighting::get().record();
    presentation["hud"] = json!(false);
    println!(
        "{}",
        json!({"frames":frames,"adapter":gpu.info.name,"tick":w.tick(),"state":w.digest(),
        "frame_ns":gpu::distribution(times),"submit_wait_ns":gpu::distribution(submits),
        "crossings":drops,"initial":initial,"pages":gpu.page_stats(),"terrain":g.terrain.borrow().stats(),
        "presentation":presentation})
    );
    Ok(())
}
pub(super) fn run(args: &[String], slot: u8) -> Result<()> {
    match args {
        [op, a, b] if op == "compare" => audit::compare(Path::new(a), Path::new(b), false),
        [op, flag, a, b] if op == "compare" && flag == "--portable" => {
            audit::compare(Path::new(a), Path::new(b), true)
        }
        [op] if op == "shots" => {
            println!("{}", serde_json::to_string_pretty(&example())?);
            Ok(())
        }
        [op, id, ticks, rest @ ..] if op == "track" => {
            let shots = follow::follow(plan(rest)?, slot, id.parse()?, ticks)?;
            println!("{}", serde_json::to_string_pretty(&shots)?);
            Ok(())
        }
        [op, t, rest @ ..] if op == "scout" => scout(plan(rest)?, slot, t.parse()?),
        [op, script, path, rest @ ..] if op == "album" => render(
            plan(rest)?,
            slot,
            Album::read(Path::new(script))?,
            Path::new(path),
        ),
        [op, n, rest @ ..] if op == "bench" => bench(plan(rest)?, slot, n.parse()?),
        _ => bail!(
            "Expected wilds [--slot N] play | demo | record FILE | smoke FILE | shots | scout TICK | track ID TICKS | album PLAN DIR | bench FRAMES, with an optional trailing world file except for shots, or wilds compare [--portable] DIR DIR"
        ),
    }
}
