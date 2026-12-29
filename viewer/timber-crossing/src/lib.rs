//! Play, inspect and retake the same accepted four-seat recording.
mod acting;
mod actors;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[path = "../../src/capture_set.rs"]
mod capture_set;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod controls;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod coverage;
#[cfg(all(windows, target_arch = "x86_64"))]
mod display;
mod field;
mod figures;
mod hearth;
mod hud;
#[cfg(feature = "cooked-materials")]
mod materials;
mod mesh;
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "../../src/expedition/shell/pacing.rs"]
mod pacing;
#[path = "../../src/parts.rs"]
mod parts;
mod party;
mod performance;
mod project;
#[cfg(feature = "protected-player")]
mod protected;
#[path = "../../src/rig_data.rs"]
mod rig_data;
mod scene;
mod session;
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "../../src/stage_startup.rs"]
mod startup;
mod storyboard;
mod structures;
mod survey;
#[cfg(test)]
mod tests;
#[path = "../../src/vector.rs"]
mod vector;
mod world;

use anyhow::{Context, Result, bail, ensure};
use scene::{Focus, Scene};
use serde_json::{Value, json};
use session::{Session, Source};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use taktvale_action::crossing::{
    CEDAR, HEARTH, Host, MAX_BYTES, MAX_TAKE_BYTES, Mission, SAMPLE, Take,
};

const USAGE: &str = "taktvale-crossing (sample | hearth | cedar | scene | schema | brief [NEW.json] | brief-schema | compose BRIEF.json [--out NEW.json] | storyboard [--tasks BRIEF.json] [--shots SHOTS.json] [--out NEW_DIRECTORY] | acting-schema | init NEW_DIRECTORY [--cedar|--watch] | audit | placement | world save BOUNDARY NEW_DIR [--placement FILE.json] [--storage-metres N] | world inspect DIR | world advance TIP STOP DIR | world watch DIR INDEX ENTITY METRES RADIUS | world export DIR NEW.json | world fork TIP DIR TAKE.json NEW_DIR | handoff INPUT [--placement FILE.json] [--svg NEW.svg] | survey TICK [--svg NEW.svg] | probe TICK | coverage TICK | profile TICK COUNT | shot TICK NEW.png | captures SHOT --next SHOT ... | startup frame|present [--late-device] | play | smoke | host PORT GUESTS | join PORT SEAT) [--project DIRECTORY | --plan PLAN.json | --take TAKE.json | --world DIR | --practice | --hearth | --cedar] [--scene SCENE.json] [--acting CUES.json] [--focus camp|fox|tree|shelter|hearth|depot|1|2|3|4] [--distance METRES] [--size hd|1080|4k] [--samples 1|4] [--path] [--clean] [--debug] [--warp] [--host offline|player|dedicated] [--start TICK] [--seat 1..4] [--save NEW.json] [--resume] [--fps 1..120] [--guide] [--stop TICK] [--background-fps 1..10] [--smoke]";

fn input(path: impl AsRef<Path>, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "Input too large");
    Ok(data)
}

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    Audit,
    Survey(u32, Option<PathBuf>),
    Handoff(u32, Option<Vec<u8>>, Option<PathBuf>),
    Store(world::Save),
    Storyboard(storyboard::Request),
    Probe(u32),
    Profile(u32, u32),
    Coverage(u32),
    Shot(u32, PathBuf),
    Play,
    Smoke,
}

struct Launch {
    scene: Scene,
    acting: acting::Acting,
    mode: Mode,
    party: Option<party::Room>,
    source: Source,
    host: Host,
    start: u32,
    seat: Option<u8>,
    save: Option<PathBuf>,
    resume: bool,
    debug: bool,
    warp: bool,
    #[cfg(feature = "protected-player")]
    protected: bool,
}

impl Launch {
    fn parse(args: &[String]) -> Result<Self> {
        let (op, flags) = args.split_first().context(USAGE)?;
        Self::command(op, flags)
    }
    fn command(op: &str, flags: &[String]) -> Result<Self> {
        let mut args = flags.iter().map(String::as_str);
        let next = |args: &mut dyn Iterator<Item = &str>| -> Result<String> {
            Ok(args.next().context(USAGE)?.to_string())
        };
        let mut endpoint = None;
        let mut mode = match op {
            "host" | "join" => {
                endpoint = Some(party::Endpoint::parse(
                    op,
                    &next(&mut args)?,
                    &next(&mut args)?,
                )?);
                Mode::Play
            }
            "audit" => Mode::Audit,
            "world" if args.next() == Some("save") => Mode::Store(world::Save {
                boundary: next(&mut args)?.parse()?,
                dir: PathBuf::from(next(&mut args)?),
                placement: None,
                metres: 1,
            }),
            "handoff" => Mode::Handoff(next(&mut args)?.parse()?, None, None),
            "storyboard" => Mode::Storyboard(storyboard::Request::default()),
            "survey" => Mode::Survey(next(&mut args)?.parse()?, None),
            "probe" => Mode::Probe(next(&mut args)?.parse()?),
            "coverage" => Mode::Coverage(next(&mut args)?.parse()?),
            "profile" => Mode::Profile(next(&mut args)?.parse()?, next(&mut args)?.parse()?),
            "shot" => Mode::Shot(next(&mut args)?.parse()?, PathBuf::from(next(&mut args)?)),
            "play" => Mode::Play,
            "smoke" => Mode::Smoke,
            _ => bail!(USAGE),
        };
        let mut scene = Scene::read(scene::DEFAULT.as_bytes())?;
        let mut source = None;
        let mut world_root = None;
        let mut host = Host::Offline;
        let mut start = None;
        let mut stop = None;
        let mut background_fps = None;
        let mut seat: Option<u8> = None;
        let mut save = None;
        let mut acting = None;
        let (mut resume, mut debug, mut warp, mut path, mut clean) =
            (false, false, false, false, false);
        let mut focus = None;
        let mut fps = None;
        let mut distance = None;
        let mut size = None;
        let mut samples = None;
        let mut seen = std::collections::BTreeSet::new();
        while let Some(flag) = args.next() {
            ensure!(seen.insert(flag), "Repeated option {flag}");
            match flag {
                "--project" if source.is_none() && !seen.contains("--scene") => {
                    let root = PathBuf::from(next(&mut args)?);
                    let mission = Mission::read(&input(root.join("plan.json"), MAX_BYTES)?)?;
                    scene = Scene::read(&input(root.join("scene.json"), 16384)?)?;
                    source = Some(Source::Plan(Box::new(mission)));
                }
                "--plan" if source.is_none() => {
                    source = Some(Source::Plan(Box::new(Mission::read(&input(
                        next(&mut args)?,
                        MAX_BYTES,
                    )?)?)))
                }
                "--world"
                    if source.is_none()
                        && !matches!(mode, Mode::Store(_))
                        && !seen.contains("--placement") =>
                {
                    let root = PathBuf::from(next(&mut args)?);
                    let loaded = world::open(&root)?;
                    world_root = Some(root.clone());
                    if !seen.contains("--scene") {
                        scene = world::scene(&root)?;
                    }
                    if let Mode::Handoff(_, placement, _) = &mut mode {
                        *placement = Some(loaded.placement);
                    }
                    source = Some(Source::Recording(Box::new(loaded.take)));
                }
                "--take" if source.is_none() => {
                    source = Some(Source::Recording(Box::new(Take::read(&input(
                        next(&mut args)?,
                        MAX_TAKE_BYTES,
                    )?)?)))
                }
                "--out" | "--shots" | "--tasks" => {
                    let Mode::Storyboard(request) = &mut mode else {
                        bail!("Use {flag} with storyboard");
                    };
                    let file = PathBuf::from(next(&mut args)?);
                    match flag {
                        "--out" => request.output = Some(file),
                        "--shots" => request.shots = Some(file),
                        _ => {
                            ensure!(source.is_none(), "Choose a single storyboard source");
                            source = Some(request.compose(&file)?);
                        }
                    }
                }
                "--svg" => {
                    let (Mode::Survey(_, output) | Mode::Handoff(_, _, output)) = &mut mode else {
                        bail!("Use --svg with survey or handoff");
                    };
                    *output = Some(PathBuf::from(next(&mut args)?));
                }
                "--placement" if !seen.contains("--world") => {
                    let (Mode::Handoff(_, file, _)
                    | Mode::Store(world::Save {
                        placement: file, ..
                    })) = &mut mode
                    else {
                        bail!("Use --placement with handoff or world save");
                    };
                    *file = Some(input(
                        next(&mut args)?,
                        taktvale_action::crossing::ownership::MAX_CONFIG,
                    )?);
                }
                "--storage-metres" => {
                    let Mode::Store(save) = &mut mode else {
                        bail!("Use --storage-metres with world save");
                    };
                    save.metres = next(&mut args)?.parse()?;
                }
                "--cedar" if source.is_none() => {
                    source = Some(Source::Plan(Box::new(Mission::read(CEDAR.as_bytes())?)));
                }
                "--hearth" if source.is_none() => {
                    source = Some(Source::Plan(Box::new(Mission::read(HEARTH.as_bytes())?)));
                }
                "--practice" if source.is_none() => {
                    let mut m: Value = serde_json::from_str(SAMPLE)?;
                    m["ticks"] = json!(1800);
                    m["orders"] = json!([]);
                    source = Some(Source::Plan(Box::new(Mission::read(&serde_json::to_vec(
                        &m,
                    )?)?)));
                }
                "--scene" if !seen.contains("--project") => {
                    scene = Scene::read(&input(next(&mut args)?, 16384)?)?
                }
                "--host" => {
                    host = match args.next() {
                        Some("player") => Host::Player,
                        Some("dedicated") => Host::Dedicated,
                        Some("offline") => Host::Offline,
                        _ => bail!("Choose player, dedicated or offline"),
                    }
                }
                "--stop" if matches!(endpoint, Some(party::Endpoint::Host { .. })) => {
                    stop = Some(next(&mut args)?.parse::<u32>()?)
                }
                "--background-fps" if endpoint.is_some() => {
                    let rate = next(&mut args)?.parse::<u16>()?;
                    ensure!((1..=10).contains(&rate), "Background FPS outside 1..10");
                    background_fps = Some(rate);
                }
                "--guide" if endpoint.is_some() => {}
                "--smoke" if endpoint.is_some() => mode = Mode::Smoke,
                "--start" => start = Some(next(&mut args)?.parse::<u32>()?),
                "--seat" => seat = Some(next(&mut args)?.parse()?),
                "--save" => save = Some(PathBuf::from(next(&mut args)?)),
                "--fps" => fps = Some(next(&mut args)?.parse::<u16>()?),
                "--distance" => distance = Some(next(&mut args)?.parse::<f32>()?),
                "--samples" => samples = Some(next(&mut args)?.parse::<u8>()?),
                "--size" => {
                    size = Some(match args.next() {
                        Some("hd") => [1280, 720],
                        Some("1080") => [1920, 1080],
                        Some("4k") => [3840, 2160],
                        _ => bail!("Choose hd, 1080 or 4k"),
                    })
                }
                "--acting" => acting = Some(next(&mut args)?),
                "--resume" => resume = true,
                "--debug" => debug = true,
                "--warp" => warp = true,
                "--path" => path = true,
                "--clean" => clean = true,
                "--focus" => {
                    focus = Some(match args.next() {
                        Some("camp") => Focus::Camp,
                        Some("fox") => Focus::Fox,
                        Some("shelter") => Focus::Shelter,
                        Some("hearth") => Focus::Hearth,
                        Some("depot") => Focus::Depot,
                        Some("tree") => Focus::Tree,
                        Some("1") => Focus::Seat1,
                        Some("2") => Focus::Seat2,
                        Some("3") => Focus::Seat3,
                        Some("4") => Focus::Seat4,
                        _ => bail!("Unknown focus"),
                    })
                }
                _ => bail!(USAGE),
            }
        }
        let default_cedar = matches!(mode, Mode::Handoff(..) | Mode::Store(_)) && source.is_none();
        let source = if let Some(s) = source {
            s
        } else if default_cedar {
            Source::Plan(Box::new(Mission::read(CEDAR.as_bytes())?))
        } else {
            Source::Plan(Box::new(Mission::read(SAMPLE.as_bytes())?))
        };
        if (default_cedar || seen.contains("--cedar")) && !seen.contains("--scene") {
            scene = Scene::read(include_bytes!("../cedar.json"))?;
        }
        if let Mode::Store(request) = &mode {
            ensure!(
                seen.iter().all(|&s| matches!(
                    s,
                    "--project"
                        | "--plan"
                        | "--take"
                        | "--cedar"
                        | "--hearth"
                        | "--scene"
                        | "--placement"
                        | "--storage-metres"
                )),
                "World save accepts one recording, scene, placement and storage width"
            );
            ensure!(
                request.boundary <= source.limit(),
                "World save exceeds recording"
            );
        }
        if mode == Mode::Audit {
            ensure!(
                seen.iter().all(|&s| matches!(
                    s,
                    "--project" | "--plan" | "--take" | "--hearth" | "--cedar" | "--world"
                )),
                "Audit accepts a project, plan, take, saved world or built-in guide"
            );
        }
        if let Mode::Survey(tick, ref path) | Mode::Handoff(tick, _, ref path) = mode {
            ensure!(
                seen.iter().all(|&s| matches!(
                    s,
                    "--project"
                        | "--plan"
                        | "--take"
                        | "--world"
                        | "--hearth"
                        | "--cedar"
                        | "--scene"
                        | "--svg"
                        | "--placement"
                )),
                "Use a project, plan, take or built-in guide, a scene and optional SVG output"
            );
            if matches!(mode, Mode::Handoff(..)) {
                ensure!(tick < source.limit(), "Handoff requires a recorded input");
            } else {
                ensure!(tick <= source.limit(), "Survey exceeds available turns");
            }
            if let Some(path) = path {
                fresh(path, "svg")?;
            }
        }
        if let Mode::Storyboard(ref job) = mode {
            ensure!(
                job.output.is_some() || (!debug && !warp),
                "Storyboard preview does not use the GPU"
            );
            ensure!(
                size.is_none() && focus.is_none() && distance.is_none(),
                "Storyboards use 1280x720 and per-shot cameras"
            );
            scene.size = [1280, 720];
            scene.overlay = false;
        }
        if let Mode::Profile(first, count) = mode {
            ensure!(
                (1..=240).contains(&count),
                "Profile between 1 and 240 frames"
            );
            ensure!(
                first
                    .checked_add(count - 1)
                    .is_some_and(|last| last <= source.limit()),
                "Profile extends beyond the input"
            );
        }
        let window = matches!(mode, Mode::Play | Mode::Smoke);
        ensure!(
            window
                || (start.is_none()
                    && !seen.contains("--host")
                    && seat.is_none()
                    && !resume
                    && fps.is_none()),
            "Only play and smoke accept session options"
        );
        ensure!(
            window || save.is_none() || matches!(mode, Mode::Probe(_)),
            "Use --save with a session or probe"
        );
        ensure!(
            !matches!(mode, Mode::Probe(_)) || (!debug && !warp),
            "Probe never opens a graphics device"
        );
        ensure!(
            !resume || (matches!(source, Source::Recording(_)) && start.is_none()),
            "Use --resume with a take or a world and no start tick"
        );
        ensure!(
            mode != Mode::Smoke || (size.is_none() && fps.is_none() && background_fps.is_none()),
            "Smoke uses fixed dimensions and FPS"
        );
        if let Some(d) = distance {
            ensure!(
                (2.0..=110.).contains(&d),
                "Camera distance outside 2..110 metres"
            );
            scene.camera.distance = d;
        }
        if matches!(mode, Mode::Coverage(_)) {
            ensure!(
                size.is_none() && samples.is_none(),
                "Coverage uses fixed sizes and sample counts"
            );
            scene.size = [1280, 720];
            scene.samples = 1;
            scene.overlay = false;
        }
        if let Some(s) = size {
            scene.size = s;
        }
        if let Some(count) = samples {
            scene::validate_samples(count)?;
            scene.samples = count;
        }
        if let Some(rate) = fps {
            ensure!((1..=120).contains(&rate), "FPS outside 1..120");
            scene.fps = rate;
        }
        if path {
            scene.path = true;
        }
        if clean {
            scene.overlay = false;
        }
        if let Some(f) = focus {
            scene.camera.focus = f;
        }
        scene.camera.validate_target(source.mission())?;
        if let Some(peer) = &endpoint {
            ensure!(
                !seen.contains("--host") && seat.is_none(),
                "Each local party process owns its seat"
            );
            ensure!(
                !matches!(source, Source::Recording(_)) || resume,
                "Local parties use --resume with an accepted take"
            );
            seat = Some(peer.seat());
        }
        if window && seen.contains("--practice") {
            seat.get_or_insert(1);
        }
        ensure!(
            seat.is_none_or(|s| (1..=4).contains(&s)),
            "Seats are numbered 1 to 4"
        );
        let start = if resume {
            source.limit()
        } else {
            start.unwrap_or(0)
        };
        ensure!(start <= source.limit(), "Start exceeds recording");
        let party = if let Some(endpoint) = endpoint {
            let end = source.mission().ticks();
            ensure!(
                start < end && stop.is_none_or(|stop| start < stop && stop <= end),
                "Choose a nonempty party interval within the plan"
            );
            if matches!(endpoint, party::Endpoint::Host { .. }) {
                ensure!(
                    scene.turns_per_second <= 30,
                    "A local party host accepts up to 30 turns per second"
                );
            }
            Some(party::Room {
                endpoint,
                stop,
                guide: seen.contains("--guide"),
                background_fps,
            })
        } else {
            None
        };
        if let Some(root) = &world_root {
            let output = match &mode {
                Mode::Handoff(_, _, out) | Mode::Survey(_, out) => out.as_ref(),
                Mode::Shot(_, path) => Some(path),
                Mode::Storyboard(job) => job.output.as_ref(),
                _ => save.as_ref(),
            };
            if let Some(path) = output {
                world::outside(root, path)?;
            }
        }
        if let Some(dest) = &save {
            fresh(dest, "json")?;
        }
        if let Mode::Shot(_, dest) = &mode {
            fresh(dest, "png")?;
        }
        let acting = match acting {
            Some(path) => acting::Acting::read(&input(path, acting::MAX_BYTES)?, source.mission())?,
            None => acting::Acting::default(),
        };
        Ok(Self {
            scene,
            acting,
            mode,
            party,
            source,
            host,
            start,
            seat,
            save,
            resume,
            debug,
            warp,
            #[cfg(feature = "protected-player")]
            protected: false,
        })
    }
}

fn fresh(path: &Path, ext: &str) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
        "Expected a .{ext} output"
    );
    ensure!(!path.try_exists()?, "Output path already exists");
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure!(parent.is_dir(), "Output directory does not exist");
    }
    Ok(())
}

fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut output = File::create_new(path)?;
    output.write_all(bytes)?;
    output.sync_all()?;
    Ok(())
}

#[cfg(any(
    feature = "protected-player",
    test,
    all(windows, target_arch = "x86_64")
))]
fn finish_session(config: &Launch, game: &Session<'_>, result: Result<Value>) -> Result<Value> {
    let Some(path) = &config.save else {
        return result;
    };
    if result.is_err() && (config.mode != Mode::Play || game.tick() <= config.start) {
        return result;
    }
    // A failed display can still have a complete accepted prefix.
    // Live::capture rejects a turn interrupted in the host protocol.
    let take = game.take();
    #[cfg(feature = "protected-player")]
    let take = if config.protected {
        take.and_then(protected::progress)
    } else {
        take
    };
    finish_take(path, game.tick(), take, result)
}

#[cfg(any(
    feature = "protected-player",
    test,
    all(windows, target_arch = "x86_64")
))]
fn finish_take(
    path: &Path,
    tick: u32,
    take: Result<Value>,
    result: Result<Value>,
) -> Result<Value> {
    let save = take.and_then(|take| publish(path, &serde_json::to_vec(&take)?));
    match (result, save) {
        (Ok(mut value), Ok(())) => {
            value["saved"] = json!(path);
            Ok(value)
        }
        (Ok(_), Err(e)) => Err(e),
        (Err(e), Ok(())) => bail!("{e}. Saved through tick {} in {}", tick, path.display()),
        (Err(e), Err(save)) => bail!("{e}. Could not save the take: {save}"),
    }
}

fn report(
    game: &Session<'_>,
    scene: &Scene,
    world: &mesh::Mesh,
    actors: &actors::Cast,
) -> Result<Value> {
    let lens = scene.lens(game, scene.size);
    let at = |p| lens.screen(session::metres(p, scene::origin(game)), scene.size);
    let mut report = json!({"version":1,"session":game.report()?,"origin":scene::origin(game),"camera":lens.report(),
        "size":scene.size,"scene":scene,"players_px":game.world.state.players.map(at),"fox_px":at(game.world.state.creature),
        "world_triangles":world.data.len()/120,"actor_triangles":actors.triangles()});
    if actors.poses.iter().any(Option::is_some) {
        report["poses"] = json!(actors.poses);
    }
    if let Some(rule) = game.world.survival {
        report["hearth_px"] = json!(at(rule.hearth));
        report["survival"] = json!(rule);
    }
    if let Some(rule) = game.world.hauling {
        report["depot_px"] = json!(at(rule.depot));
        report["hauling"] = json!(rule);
    }
    Ok(report)
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn check_capture(args: &[String]) -> Result<()> {
    ensure!(
        matches!(args, [op, _, _, ..] if op == "shot")
            && !args
                .iter()
                .any(|s| matches!(s.as_str(), "--debug" | "--warp" | "--save")),
        "Use shot without --debug, --warp or --save"
    );
    Ok(())
}

fn execute(args: &[String]) -> Result<Value> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let [op, jobs @ ..] = args
        && op == "captures"
    {
        return capture_set::run(jobs, check_capture, execute)
            .map_err(|e| anyhow::anyhow!("{e:#}"));
    }
    if let [op, command, tail @ ..] = args
        && op == "world"
        && command != "save"
    {
        return world::command(command, tail);
    }
    if let [command, extra @ ..] = args
        && matches!(command.as_str(), "brief" | "brief-schema" | "compose")
    {
        return project::compose(command, extra);
    }
    if let [command, dest, extra @ ..] = args
        && command == "init"
    {
        return project::create(Path::new(dest), extra);
    }
    if args.len() == 1 {
        match args[0].as_str() {
            "sample" => return Ok(serde_json::from_str(SAMPLE)?),
            "hearth" => return Ok(serde_json::from_str(HEARTH)?),
            "cedar" => return Ok(serde_json::from_str(CEDAR)?),
            "placement" => {
                return Ok(serde_json::from_slice(
                    taktvale_action::crossing::ownership::PLACEMENT,
                )?);
            }
            "schema" => return Ok(taktvale_action::crossing::schema::schema()),
            "acting-schema" => return Ok(acting::schema()),
            "scene" => return Ok(serde_json::from_str(scene::DEFAULT)?),
            "--help" | "-h" => return Ok(json!({"usage":USAGE})),
            _ => {}
        }
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    let (config, probe) = if let [op, params @ ..] = args
        && op == "startup"
    {
        let (probe, flags) = startup::Probe::parse(params)?;
        let config = Launch::command("play", flags)?;
        ensure!(config.save.is_none(), "Startup does not save a take");
        (config, Some(probe))
    } else {
        (Launch::parse(args)?, None)
    };
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let config = Launch::parse(args)?;
    if let Mode::Store(save) = config.mode {
        return save.run(config.source, config.scene);
    }
    if let Mode::Storyboard(ref job) = config.mode {
        return storyboard::run(&config, job);
    }
    if config.mode == Mode::Audit {
        return Ok(match &config.source {
            Source::Plan(mission) => mission.audit()?,
            Source::Recording(take) => take.audit()?,
        });
    }
    if let Mode::Handoff(tick, ref placement, ref dest) = config.mode {
        return survey::handoff(
            config.source,
            tick,
            config.scene.title,
            placement.as_deref(),
            dest.as_deref(),
        );
    }
    if let Mode::Survey(tick, ref dest) = config.mode {
        let survey = match &config.source {
            Source::Plan(mission) => mission.survey(tick)?,
            Source::Recording(take) => take.survey(tick)?,
        };
        return survey::report(survey, config.scene.title, dest.as_deref());
    }
    let tick = match config.mode {
        Mode::Probe(t) | Mode::Shot(t, _) | Mode::Profile(t, _) | Mode::Coverage(t) => t,
        _ => config.start,
    };
    #[cfg(all(windows, target_arch = "x86_64"))]
    let ticket = display::begin(&config, probe.as_ref().is_some_and(|p| p.late));
    let game = Session::open(&config.source, tick, config.resume, config.host)?;
    let world = field::landscape(&config.scene, &game)?;
    if let Mode::Probe(_) = config.mode {
        let actors = config.cast(&game, &config.scene, None)?;
        let mut result = report(&game, &config.scene, &world, &actors)?;
        let overlay = hud::draw(&game, &config.scene, None, true);
        result["overlay_triangles"] = json!(overlay.data.len() / 120);
        if let Some(path) = &config.save {
            publish(path, &serde_json::to_vec(&game.take()?)?)?;
            result["saved"] = json!(path);
        }
        return Ok(result);
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        display::run(&config, game, world, ticket, probe)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = (config.seat, config.debug, config.warp, config.party);
        bail!("Rendering requires Windows x64. Use probe for CPU inspection.")
    }
}

#[test]
fn captures_reject_other_actions_and_devices() {
    let shot = ["shot", "1", "new.png", "--cedar"].map(String::from);
    check_capture(&shot).unwrap();
    for option in ["--debug", "--warp", "--save"] {
        let mut args = shot.to_vec();
        args.push(option.into());
        assert!(check_capture(&args).is_err());
    }
    for command in ["capture", "world", "play", "host", "join", "captures"] {
        assert!(check_capture(&[command.into(), "1".into(), "file".into()]).is_err());
    }
}

/// Run the development player, including its project and recording commands.
pub fn authoring() {
    command(execute)
}

/// Run only the offline player that consumes the installed encrypted groups.
#[cfg(feature = "protected-player")]
pub fn protected_player() {
    command(protected::run)
}

fn command(run: fn(&[String]) -> Result<Value>) {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(v) => {
            println!("{v}");
            if v.get("audit").is_some() && v["success"] != true {
                std::process::exit(5);
            }
        }
        Err(e) => {
            println!("{}", json!({"version":1,"ok":false,"error":e.to_string()}));
            std::process::exit(2);
        }
    }
}
