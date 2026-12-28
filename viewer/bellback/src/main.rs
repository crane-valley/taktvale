//! An event-driven combat camera for verified Emberford trips.
mod accents;
mod arena;
mod branch;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[path = "../../src/capture_set.rs"]
mod capture_set;
mod clip;
#[cfg(all(windows, target_arch = "x86_64"))]
mod display;
mod evasion;
mod fighters;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[path = "../../src/game_text.rs"]
pub mod game_text;
#[cfg(all(windows, target_arch = "x86_64"))]
mod hud;
mod impact;
mod motion;
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "../../src/expedition/shell/pacing.rs"]
mod pacing;
mod party;
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "../../src/player_services.rs"]
mod player_services;
mod project;
mod road;
mod scene;
mod sight;
mod startup;
mod take;
#[cfg(test)]
mod tests;
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "../../src/expedition/shell/ticks.rs"]
mod ticks;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[path = "hud/titles.rs"]
mod titles;

use anyhow::{Context, Result, bail, ensure};
use scene::{Camera, Scene};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};
use take::{Playback, Take};
use taktvale_bellback::{
    battle::Mode,
    journey::Trip,
    math::{Lens, V},
    mesh::Mesh,
    rig::{Batch, Book},
    wind::{Volume, Weather},
};

fn bytes(file: &str, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(file)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "File exceeds {limit} bytes");
    Ok(data)
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

enum Source {
    Sample,
    Recording(String),
    Brief(String),
    Cooked(String, String),
}

struct Session {
    take: Take,
    scene: Scene,
    weather: Weather,
    book: Book,
}
struct Image {
    seat: usize,
    models: Mesh,
    guardian_vertices: u32,
    scene_vertices: u32,
    particles: Vec<u8>,
    batch: Batch,
    wind: std::sync::Arc<Volume>,
    lens: Lens,
    focus: Option<V>,
    gestures: Vec<taktvale_bellback::journey::pickup::Gesture>,
    motion: Option<motion::Sample>,
}

impl Session {
    fn new(take: Take, scene: Scene, weather: Weather) -> Result<Self> {
        let mut book = Book::new()?;
        if scene.expedition {
            book.add_with(include_bytes!("../../art/emberford.tvr"), |_| {})?;
        }
        Ok(Self {
            take,
            scene,
            weather,
            book,
        })
    }

    fn playback(&self, take: &Take) -> Result<Playback> {
        let mut play = Playback::new(take)?;
        if let Some(settings) = self.scene.dynamics {
            play.physics_guardian = self.scene.guardian_motion.clone();
            play.physics_impact = self.scene.impact_style().unwrap_or_default();
            play.physics = Some(taktvale_bellback::battle::physics::Ensemble::new(
                settings,
                self.scene.fighter_motion.unwrap_or_default(),
                self.weather,
            )?);
        }
        Ok(play)
    }

    fn frame_lens(
        &self,
        playback: &Playback,
        camera: Camera,
        size: [u32; 2],
        seat: usize,
        trip: Option<&Trip<'_>>,
        mode: Mode,
    ) -> Result<Lens> {
        let game = playback.trip.game();
        if let Some(lens) = camera.mounted(game.mission(), &self.scene.landmarks, size)? {
            return Ok(lens);
        }
        Ok(match trip {
            Some(t) if !t.fighting() => camera.road(t, size, &self.scene.landmarks),
            _ => camera.lens(
                game.hunt().state(),
                seat,
                size,
                playback.physics.as_ref().filter(|_| mode == Mode::Colour),
            ),
        })
    }

    fn followed_seat(&self, playback: &Playback, camera: Camera) -> usize {
        match camera.subject {
            Some(a)
                if a.site.is_none()
                    || playback.trip.game().state().stage
                        != taktvale_action::frontier::Stage::Encounter =>
            {
                a.slot as usize
            }
            _ => self.scene.seat,
        }
    }

    fn prepare(&self, playback: &Playback, camera: Camera, size: [u32; 2]) -> Result<Image> {
        self.build(playback, camera, size, Mode::Colour, self.scene.indicators)
    }

    fn build(
        &self,
        playback: &Playback,
        camera: Camera,
        size: [u32; 2],
        mode: Mode,
        indicators: bool,
    ) -> Result<Image> {
        self.compose(playback, camera, size, mode, indicators, None)
    }

    fn compose(
        &self,
        playback: &Playback,
        camera: Camera,
        size: [u32; 2],
        mode: Mode,
        indicators: bool,
        fixed: Option<Lens>,
    ) -> Result<Image> {
        let hunt = playback.trip.game().hunt();
        let seat = self.followed_seat(playback, camera);
        let trip = self
            .scene
            .expedition
            .then(|| Trip::new(playback.trip.game(), seat))
            .transpose()?;
        let impact = self.scene.impact_style().filter(|_| {
            mode == Mode::Colour
                && playback.trip.game().state().stage == taktvale_action::frontier::Stage::Encounter
        });
        let guardian_lag = playback.impact.guardian_lag(impact.unwrap_or_default());
        let motion = self
            .scene
            .guardian_motion
            .as_ref()
            .and_then(|score| score.sample(playback.trip.game(), guardian_lag));
        let (mut models, guardian_vertices) = if trip.as_ref().is_some_and(|r| !r.fighting()) {
            (Mesh::default(), 0)
        } else {
            playback.models.present_parts(
                hunt,
                seat,
                mode,
                indicators,
                taktvale_bellback::battle::models::Presentation {
                    fallen: playback.physics.as_ref().and_then(|p| p.fallen()),
                    guardian: motion.map(|s| s.offset).unwrap_or_default(),
                    guardian_lag,
                    style: self.scene.fighter_motion.unwrap_or_default(),
                    fighters: playback.impact.sample(impact.unwrap_or_default()),
                },
            )
        };
        let lens = match fixed {
            Some(lens) => lens,
            None => self.frame_lens(playback, camera, size, seat, trip.as_ref(), mode)?,
        };
        let mut focus = None;
        let mut gestures = Vec::new();
        if let Some(t) = &trip {
            t.visible()?;
            if !t.fighting() {
                focus = Some(t.feet());
            }
            gestures = t.populate_animated(
                &mut models,
                lens,
                mode,
                indicators,
                Some(taktvale_bellback::journey::pickup::Travelers {
                    history: &playback.pickups,
                    style: self.scene.pickup,
                    sparks: self.scene.sparks,
                }),
            )?;
        }
        let simulated = playback.physics.as_ref().filter(|_| focus.is_none());
        let wind = simulated
            .and_then(|sim| sim.wind(playback.boundary()))
            .unwrap_or_else(|| {
                let mut wind = Volume::default();
                wind.refresh_tick(
                    self.weather,
                    playback.boundary(),
                    focus.unwrap_or_default(),
                    &models.gusts,
                );
                std::sync::Arc::new(wind)
            });
        if mode == Mode::Colour
            && let Some(sim) = simulated
        {
            sim.dress(&mut models.draws)?;
        }
        let scene_vertices = models.count();
        let mut particles = impact.map_or_else(Vec::new, |style| {
            playback.impact.paint(
                style,
                &mut models,
                &wind,
                lens,
                simulated.into_iter().flat_map(|p| p.impacts()),
            )
        });
        if mode == Mode::Colour {
            let m = playback.trip.game().mission();
            for item in self
                .scene
                .landmarks
                .iter()
                .filter(|item| item.land_seed == m.land.seed)
            {
                item.animate(
                    &mut models,
                    item.base(m).context("Off-map landmark")?,
                    playback.boundary(),
                    &playback.trip.game().state().progress,
                    &wind,
                    self.scene.sparks,
                );
            }
            accents::paint(
                &mut models,
                &wind,
                playback.boundary(),
                self.scene.leaves,
                self.scene.sparks,
                trip.as_ref(),
            );
            if focus.is_some() && !models.puffs.is_empty() {
                particles = taktvale_bellback::mesh::billboards(&mut models.puffs, lens);
            }
        }
        let batch = self.book.batch(&models, &wind)?;
        Ok(Image {
            seat,
            focus,
            gestures,
            motion,
            models,
            guardian_vertices,
            scene_vertices,
            particles,
            batch,
            wind,
            lens,
        })
    }

    fn describe(&self, playback: &Playback, image: &Image) -> Value {
        let trip = playback.trip.game();
        let t = playback.boundary();
        let mut events = json!(playback.events);
        if let Some(e) = &playback.events {
            events["starts"] = json!(e.starts);
        }
        let mut record = json!({
            "boundary":t, "last_input":t.checked_sub(1),
            "state":trip.digest(),"trace":trip.trace(),
            "fight":trip.hunt().state(),
            "events":events,"checks":playback.checks,
            "camera":image.lens.record(),
            "impacts":image.models.sources.iter().filter(|source| source.kind.hit()).map(|source|json!({"kind":source.kind,"age":source.elapsed,"point_m":source.at.array(),
                "screen_uv":image.lens.project(source.at),"axis":source.axis.array()})).collect::<Vec<_>>(),
            "pose":{"joints":image.models.draws.len(),"vertices":image.batch.vertices,
                "joint_bytes":image.batch.poses.len(),"tile_bytes":image.batch.tiles.len(),
                "auxiliary_vertices":image.models.count(),"book_sha256":digest(&self.book.bytes),
                "joint_sha256":digest(&image.batch.poses),"tiles_sha256":digest(&image.batch.tiles)},
            "wind":image.wind.record(),
        });
        if self.scene.fighter_motion.is_some()
            && trip.state().stage == taktvale_action::frontier::Stage::Encounter
        {
            record["fighter_pose"] = json!(fighters::describe(&image.models.draws, image.seat));
        }
        if let Some(style) = self.scene.impact_style()
            && trip.state().stage == taktvale_action::frontier::Stage::Encounter
            && !image.models.draws.is_empty()
        {
            record["impact_motion"] = playback.impact.describe(style);
            record["pose"]["particle_vertices"] = json!(image.particles.len() / 40);
        }
        if let Some(sim) = &playback.physics
            && trip.state().stage == taktvale_action::frontier::Stage::Encounter
        {
            record["dynamics"] = sim.report();
        }
        if self.scene.guardian_motion.is_some() {
            record["guardian_motion"] = json!(image.motion);
        }
        if self.scene.expedition {
            let seat = image.seat;
            let site = trip.next_site(seat).map(|i| &trip.mission().land.sites[i]);
            let s = trip.state();
            record["expedition"] = json!({
                "stage":s.stage, "end":trip.finished(), "seat":seat,
                "progress":s.progress,"camp":s.camp,"party":s.team,
                "destination":site, "waypoint":trip.next_point(seat),
                "activity":playback.activity.actions,"blocked":playback.activity.blocked,
                "returned":playback.activity.returned,"frozen":playback.activity.frozen,
                "terrain_focus_m":image.focus.map(V::array),
                "emitters":image.models.sources.iter().filter(|source| !source.kind.hit()).map(|source|json!({
                    "kind":source.kind,"age":source.elapsed,"point_m":source.at.array(),"screen_uv":image.lens.project(source.at)
                })).collect::<Vec<_>>()
            });
            if !self.scene.landmarks.is_empty() {
                let m = trip.mission();
                record["expedition"]["landmarks"] = json!(
                    self.scene
                        .landmarks
                        .iter()
                        .filter_map(|item| {
                            let mut info = item.inspect(m, image.lens)?;
                            if let Some(signal) = item.signal_report(t, &s.progress) {
                                info["signal"] = signal;
                            }
                            Some(info)
                        })
                        .collect::<Vec<_>>()
                );
            }
            if self.scene.pickup.is_some() {
                record["expedition"]["pickups"] = json!(image.gestures);
            }
        }
        self.take
            .describe_boundary(&mut record, playback.boundary());
        record
    }

    fn plan(&self) -> Value {
        let shots = shot_list(&self.take, &self.scene);
        json!({"version":1,"take":self.take.identity(),"scene":self.scene,
            "wind":self.weather,"shots":shots})
    }

    fn camera(&self, id: &str) -> Result<(u32, Camera)> {
        resolve_view(&self.take, &self.scene, id)
    }
}

fn resolve_view(take: &Take, scene: &Scene, id: &str) -> Result<(u32, Camera)> {
    if let Ok(t) = id.parse::<u32>() {
        return Ok((t, scene.camera));
    }
    let shot = scene
        .shots
        .iter()
        .find(|s| s.id == id)
        .context("Unknown shot or boundary")?;
    ensure!(
        shot.on_map(&take.marks),
        "Shot belongs to another map. Run plan"
    );
    let t = shot
        .resolve(&take.marks)
        .context("Shot not in the recorded view. Run plan to see available shots")?;
    Ok((t, shot.view(&take.marks)))
}

fn shot_boundary(take: &Take, scene: &Scene, shot: &scene::Shot) -> Result<u32, &'static str> {
    shot.resolve(&take.marks).ok_or_else(|| {
        if !shot.on_map(&take.marks) {
            "other_map"
        } else if take.marks.at(shot.event).is_none() {
            "missing_event"
        } else if scene.expedition {
            "outside_recording"
        } else {
            "outside_encounter"
        }
    })
}

fn shot_list(take: &Take, scene: &Scene) -> Vec<Value> {
    scene
        .shots
        .iter()
        .map(|shot| {
            let result = shot_boundary(take, scene, shot);
            let at = result.ok();
            let status = result.err().unwrap_or("ready");
            let mut row = json!({"id":shot.id, "event":shot.event, "shift":shot.shift,
            "boundary":at, "status":status});
            if let Some(t) = at {
                take.describe_boundary(&mut row, t);
            }
            row
        })
        .collect()
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn check_capture(args: &[String]) -> Result<()> {
    let request = request(args)?;
    ensure!(
        matches!(request.op, "shot" | "zones" | "hud" | "controls"),
        "Use shot, zones, hud or controls"
    );
    Ok(())
}

#[test]
fn captures_use_the_actual_command_after_the_trip_flags() {
    for (args, ok) in [
        ("shot 1 new.png", true),
        ("--view file id --cooked film id hud event file", true),
        ("--project path zones 1 new.png", true),
        ("--wind breeze controls 0 out.png", true),
        ("--project shot play 1 new.png", false),
        ("--view view shot host port seats new.png", false),
        ("--scene shot watch", false),
        ("road launch shot out.png", false),
        ("verify 1", false),
        ("captures shot 1 file", false),
        ("shot 1", false),
    ] {
        let request: Vec<_> = args.split_whitespace().map(String::from).collect();
        assert_eq!(check_capture(&request).is_ok(), ok, "{args}");
    }
}

fn run(args: &[String]) -> Result<Value> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let [op, jobs @ ..] = args
        && op == "captures"
    {
        return capture_set::run(jobs, check_capture, run);
    }
    let start = std::time::Instant::now();
    if let [file] = args
        && road::game::is_game(Path::new(file))
    {
        return road::game::launch(Path::new(file), None);
    }
    if let [task, rest @ ..] = args
        && task == "project"
    {
        return project::run(rest);
    }
    if let [task, rest @ ..] = args
        && task == "road"
    {
        return road::run(rest);
    }
    if let [task, rest @ ..] = args
        && task == "scene"
    {
        return scene::cook::run(rest);
    }
    trip(start, request(args)?)
}

struct Request<'a> {
    source: Option<Source>,
    scene: Option<scene::cook::Input<'a>>,
    wind: Option<&'a str>,
    project: Option<&'a str>,
    campaign: Option<(&'a str, Option<&'a str>)>,
    route: Option<&'a str>,
    bundled: bool,
    op: &'a str,
    args: &'a [String],
}

fn request(args: &[String]) -> Result<Request<'_>> {
    let (mut source, mut scene, mut wind) = (None, None, None);
    let mut project = None;
    let (mut campaign, mut route) = (None, None);
    let mut bundled = false;
    let mut rest = args;
    while let [flag, value, tail @ ..] = rest {
        match flag.as_str() {
            "--project" if project.is_none() => project = Some(value.as_str()),
            "--campaign" if campaign.is_none() => campaign = Some((value.as_str(), None)),
            "--book" | "--game" if campaign.is_none() => {
                bundled = flag == "--game";
                let (id, next) = tail
                    .split_first()
                    .context("Missing campaign product identity")?;
                campaign = Some((value.as_str(), Some(id.as_str())));
                rest = next;
                continue;
            }
            "--route" if route.is_none() => route = Some(value.as_str()),
            "--cooked" if source.is_none() => {
                let (id, next) = tail.split_first().context("Missing cooked file identity")?;
                source = Some(Source::Cooked(value.clone(), id.clone()));
                rest = next;
                continue;
            }
            "--save" if source.is_none() => source = Some(Source::Recording(value.clone())),
            "--brief" if source.is_none() => source = Some(Source::Brief(value.clone())),
            "--scene" | "--view" if scene.is_none() => {
                let (input, next) = crate::scene::cook::Input::parse(flag, value, tail)?;
                scene = Some(input);
                rest = next;
                continue;
            }
            "--wind" if wind.is_none() => wind = Some(value.as_str()),
            _ => break,
        }
        rest = tail;
    }
    let op = rest.first().context("Missing command")?.as_str();
    let args = &rest[1..];
    let args_ok = match op {
        "plan" | "smoke" => args.is_empty(),
        "startup" => match args {
            [mode] => matches!(mode.as_str(), "cpu" | "frame" | "present"),
            [mode, flag] => {
                matches!(mode.as_str(), "frame" | "present")
                    && matches!(flag.as_str(), "--serial" | "--late-device")
            }
            _ => false,
        },
        "watch" => args.len() <= 1,
        "play" | "play-smoke" => matches!(args.len(), 1 | 2),
        "entry" => args.len() == 1,
        "host" | "join" => args.len() >= 3,
        "compare" => args.len() == 3,
        "diff" => args.len() == 2,
        "extract" => args.len() == 5,
        "sight" => matches!(args.len(), 1 | 2),
        "sight-check" => matches!(args.len(), 1) || matches!(args, [_, flag, _] if flag == "--fit"),
        "clip-plan" | "clip-check" | "inspect" | "explain" | "verify" | "album" => args.len() == 1,
        "evade" => matches!(args.len(), 2 | 3),
        "clip" | "shot" | "zones" | "hud" | "controls" | "branch" => args.len() == 2,
        _ => false,
    };
    ensure!(
        args_ok,
        "Use project new|check|build|verify|weapon, or [--project DIR], or [--campaign DIR --route PATH | --book FILE ID --scene FILE --route PATH | --game FILE ID --route PATH], or [--save FILE | --brief FILE | --cooked FILE ID] [--scene FILE] [--wind PROFILE] plan | startup cpu | startup frame|present [--serial | --late-device] | inspect FRAME | sight FRAME [TARGET] | sight-check REQUEST [--fit NEW_SCENE] | explain FRAME | evade FRAME SLOT [NEW_DIR] | verify FRAME | shot FRAME NEW.png | captures COMMAND --next COMMAND ... | zones FRAME NEW.png | album NEW_DIR | clip-plan REQUEST | clip REQUEST NEW_DIR | clip-check DIR | extract SEAT EVENT SHIFT TICKS NEW_PLAN | branch PLAN NEW_SAVE | diff LEFT_PLAN RIGHT_PLAN | compare LEFT_PLAN RIGHT_PLAN NEW_DIR | watch [FRAME] | play [FRAME] NEW_SAVE | hud FRAME NEW.png | controls FRAME NEW.png | smoke | play-smoke [FRAME] NEW_SAVE | entry NEW_SAVE | host PORT SEATS NEW_SAVE | join PORT SLOT NEW_SAVE [--buffered] [--guide | --orders PLAN | --smoke] [--until BOUNDARY] [--fast]"
    );
    ensure!(
        project.is_none() || (source.is_none() && scene.is_none() && wind.is_none()),
        "A project supplies its own mission, scene and wind"
    );
    ensure!(
        campaign.is_some() == route.is_some(),
        "Use --campaign DIR, --book FILE ID or --game FILE ID with --route CHAPTER[,CHAPTER...]"
    );
    ensure!(
        campaign.is_none() || (project.is_none() && source.is_none()),
        "Use one mission source"
    );
    ensure!(
        op != "startup" || (campaign.is_none() && project.is_none()),
        "Use a trip and view with startup"
    );
    Ok(Request {
        source,
        scene,
        wind,
        project,
        campaign,
        route,
        bundled,
        op,
        args,
    })
}

fn trip(start: std::time::Instant, request: Request<'_>) -> Result<Value> {
    let Request {
        source,
        scene,
        wind,
        project,
        campaign,
        route,
        bundled,
        op,
        args,
    } = request;
    if op == "clip-check" {
        ensure!(
            campaign.is_none()
                && project.is_none()
                && source.is_none()
                && scene.is_none()
                && wind.is_none(),
            "clip-check reads all inputs from the capture directory"
        );
        return clip::check(Path::new(&args[0]));
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    let mut device = None;
    let mut draft = None;
    let (take, scene, weather) = if let (Some((file, id)), Some(path)) = (campaign, route) {
        let weather = Weather::read(wind.unwrap_or("breeze"))?;
        let (take, scene, info) = match (id, scene) {
            (Some(id), None) if bundled => road::game::capture(Path::new(file), id, path)?,
            _ if bundled => bail!("A .tvg file supplies its own scene"),
            (None, None) => road::draft::open(Path::new(file), path)?,
            (Some(id), Some(input)) => road::draft::product(Path::new(file), id, input, path)?,
            (Some(_), None) => {
                bail!("A campaign product needs --scene FILE or --view FILE ID for capture")
            }
            (None, Some(_)) => bail!("A campaign project supplies its own scene"),
        };
        draft = Some(info);
        (take, scene, weather)
    } else if let Some(dir) = project {
        project::open(Path::new(dir))?
    } else {
        let scene = match scene {
            None => Scene::read(scene::DEFAULT.as_bytes())?,
            Some(input) => input.read()?.0,
        };
        let weather = Weather::read(wind.unwrap_or("breeze"))?;
        let source = source.unwrap_or(Source::Sample);
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            device = display::startup::begin(op, args);
        }
        let reading = std::time::Instant::now();
        let take = if scene.expedition {
            Take::expedition(&source)?
        } else {
            Take::load(&source)?
        };
        if op == "startup" {
            return startup::run(
                start,
                reading,
                take,
                scene,
                weather,
                args,
                #[cfg(all(windows, target_arch = "x86_64"))]
                device,
            );
        }
        (take, scene, weather)
    };
    taktvale_bellback::landmarks::Landmark::check_map(&scene.landmarks, &take.local().mission)?;
    if matches!(op, "explain" | "evade") {
        let (boundary, camera) = resolve_view(&take, &scene, &args[0])?;
        ensure!(
            take.marks.visible(boundary),
            "Boundary outside the recorded view"
        );
        if op == "evade" {
            let study = evasion::Study::search(&take, boundary, args[1].parse()?)?;
            if let Some(path) = args.get(2) {
                evasion::write(
                    Path::new(path),
                    &take.recording,
                    &study,
                    scene,
                    camera,
                    weather,
                )?;
            }
            return Ok(study.report);
        }
        let report = take
            .local()
            .explain(boundary, false)
            .map_err(anyhow::Error::msg)?;
        let mut report = json!(report);
        take.describe_boundary(&mut report, boundary);
        take::describe_world(&mut report, &take.recording);
        return Ok(report);
    }
    if matches!(op, "clip" | "clip-plan") {
        let plan = clip::Plan::compile(
            &take,
            &scene,
            weather,
            &bytes(&args[0], clip::REQUEST_LIMIT)?,
        )?;
        if op == "clip-plan" {
            return Ok(plan.report);
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            let game = Session::new(take, scene, weather)?;
            return display::clip::write(&game, &plan, Path::new(&args[1]));
        }
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        bail!("Clip capture requires Windows x64 with D3D12");
    }
    if op == "extract" {
        return branch::extract(
            &take,
            args[0].parse()?,
            serde_json::from_value(json!(args[1]))?,
            args[2].parse()?,
            args[3].parse()?,
            Path::new(&args[4]),
        );
    }
    if op == "diff" {
        return Ok(branch::pair::Pair::read(&take, &args[0], &args[1])?.report(&take));
    }
    if op == "entry" {
        return party::entry(&take, &args[0]);
    }
    if matches!(op, "host" | "join") {
        let job = party::Job::parse(&take, op, args)?;
        if job.headless() {
            return job.run(&party::Cancel::default(), &mut ());
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            let mut scene = scene;
            scene.seat = job.seat();
            return display::window::party(&Session::new(take, scene, weather)?, job);
        }
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        bail!("Use --guide or --orders for a headless party");
    }
    let game = Session::new(take, scene, weather)?;
    if op == "plan" {
        let mut plan = game.plan();
        if let Some(info) = draft {
            plan["draft"] = info;
        }
        return Ok(plan);
    }
    if op == "sight-check" {
        let request = bytes(&args[0], sight::check::LIMIT)?;
        let mut result = sight::check::run(game, &request, args.get(2).map(Path::new))?;
        if let Some(info) = draft {
            result["draft"] = info;
        }
        return Ok(result);
    }
    if op == "compare" {
        #[cfg(all(windows, target_arch = "x86_64"))]
        return display::compare::write(game, &args[0], &args[1], Path::new(&args[2]));
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        bail!("Image comparison requires Windows x64 with D3D12");
    }
    if op == "branch" {
        return branch::run(&game.take, &args[0], Path::new(&args[1]));
    }
    let mut playback = game.playback(&game.take)?;
    if op == "album" {
        return render_album(&game, &mut playback, Path::new(&args[0]));
    }
    if matches!(op, "play" | "play-smoke") {
        #[cfg(all(windows, target_arch = "x86_64"))]
        return display::window::takeover(&game, playback, args, op == "play-smoke", device);
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        bail!("Live play requires Windows x64 with D3D12");
    }
    if matches!(op, "watch" | "smoke") {
        #[cfg(all(windows, target_arch = "x86_64"))]
        return display::window::watch(&game, playback, args.first(), op == "smoke", device);
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        bail!("Window playback requires Windows x64 with D3D12");
    }
    let (t, mut camera) = game.camera(&args[0])?;
    if op == "controls" {
        camera = camera.controlled();
    }
    playback.seek(&game.take, t)?;
    let image = if op == "zones" {
        game.build(&playback, camera, game.scene.size, Mode::Contact, true)?
    } else if matches!(op, "hud" | "controls") {
        game.build(&playback, camera, game.scene.size, Mode::Colour, true)?
    } else {
        game.prepare(&playback, camera, game.scene.size)?
    };
    let mut report = game.describe(&playback, &image);
    report["version"] = json!(1);
    report["view"] = json!(if matches!(op, "zones" | "hud" | "controls") {
        op
    } else {
        "colour"
    });
    report["take"] = game.take.identity();
    if let Some(info) = draft {
        report["draft"] = info;
    }
    report["scene"] = json!(game.scene);
    report["weather"] = json!(game.weather);
    match op {
        "inspect" => {}
        "sight" => {
            report["sight"] = sight::run(
                &game,
                &playback,
                &image,
                camera,
                args.get(1).map(String::as_str),
            )?;
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        "shot" | "zones" | "hud" | "controls" => {
            let overlay = if matches!(op, "hud" | "controls") {
                let driver = if op == "controls" {
                    hud::Driver::Solo { guide: false }
                } else {
                    hud::Driver::Replay
                };
                hud::draw(
                    &playback,
                    image.seat,
                    game.scene.size,
                    false,
                    true,
                    (driver, camera.azimuth),
                )
            } else {
                Mesh::default()
            };
            report["render"] = display::shot(&game, t, &image, &overlay.data, Path::new(&args[1]))?
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        "verify" => report["verification"] = display::verify(&game, t, &image)?,
        _ => bail!("Rendering requires Windows x64 with D3D12"),
    }
    Ok(report)
}

#[cfg(all(windows, target_arch = "x86_64"))]
use display::render_album;

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn render_album(_game: &Session, _playback: &mut Playback, _path: &Path) -> Result<Value> {
    bail!("Rendering requires Windows x64 with D3D12")
}

fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match run(&args) {
        Ok(value) => {
            println!("{value}");
            if value["ok"] == false
                && (value["kind"] == "sight_check"
                    || args
                        .first()
                        .is_some_and(|s| matches!(s.as_str(), "project" | "road")))
            {
                std::process::ExitCode::from(3)
            } else {
                std::process::ExitCode::SUCCESS
            }
        }
        Err(e) => {
            let mut reply = json!({"version":1,"error":format!("{e:#}")});
            if let Some(issue) = e.downcast_ref::<project::Problem>() {
                reply["problem"] = json!(issue.0);
            }
            eprintln!("{reply}");
            std::process::ExitCode::from(2)
        }
    }
}
