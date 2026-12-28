//! Play a settlement, inspect a replay, or host one local save.
#[path = "camp/alder.rs"]
pub(crate) mod alder;
#[path = "camp/host.rs"]
mod host;
#[path = "camp/mill.rs"]
mod mill;
#[cfg(alder_standalone)]
#[path = "camp/online.rs"]
mod online;
#[path = "camp/panel.rs"]
mod panel;
use crate::game_text::Message as M;
use panel::Notice;
#[path = "camp/places.rs"]
pub(crate) mod places;
#[path = "camp/props.rs"]
mod props;
#[cfg(alder_standalone)]
#[path = "camp/settings.rs"]
mod settings;
#[path = "camp/still.rs"]
mod still;
#[cfg(test)]
#[path = "camp/tests.rs"]
mod tests;

#[cfg(not(alder_standalone))]
use crate::stream;
use crate::{
    Controls, Key,
    gpu::{Frame, Gpu, Mode},
    math::*,
    mesh::*,
    shell::{self, Screen},
};
use anyhow::{Context, Result, bail, ensure};
const FAIR: &str = include_str!("../../scenes/alder-fair.json");
use std::{fs::File, io::Write, path::Path, time::Duration};
use taktvale_action::camp::{store::Store, *};

#[derive(Clone, Copy, Default)]
struct Pose {
    yaw: f32,
    walk: u8,
    work: u8,
    from: V,
}
struct Village {
    #[cfg(alder_standalone)]
    menu: crate::player_services::Menu,
    world: Camp,
    terrain: Mesh,
    #[cfg(alder_standalone)]
    opening: Option<crate::gpu::Ready>,
    props: props::Lots,
    camera: Camera,
    controls: Controls,
    poses: [Pose; 4],
    seat: usize,
    target: usize,
    item: usize,
    frames: u32,
    budget: u64,
    mode: Mode,
    help: bool,
    paused: bool,
    hide: bool,
    inspecting: bool,
    message: Option<Notice>,
    ttl: u16,
    count: u64,
    script: Option<Plan>,
    record: Option<Plan>,
    host: Option<host::Host>,
    #[cfg(alder_standalone)]
    link: Option<crate::online::Link>,
    full: bool,
    #[cfg(alder_standalone)]
    fps: Option<u16>,
    clock: u32,
    ready: u32,
}

#[cfg(alder_standalone)]
use crate::project::{plan, simulate};
#[cfg(not(alder_standalone))]
fn plan(args: &[String]) -> Result<Plan> {
    use std::io::Read;
    match args {
        [] => Plan::read(SAMPLE.as_bytes()).map_err(anyhow::Error::msg),
        [arg] if arg == "--fair" => Plan::read(FAIR.as_bytes()).map_err(anyhow::Error::msg),
        [file] => {
            let mut bytes = Vec::new();
            File::open(file)?
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            Plan::read(&bytes).map_err(anyhow::Error::msg)
        }
        _ => bail!("Supply a single settlement plan"),
    }
}
fn starting(args: &[String]) -> Result<Plan> {
    let mut p = plan(args)?;
    if args.is_empty() {
        p.inputs.clear();
    }
    Ok(p)
}

#[cfg(not(alder_standalone))]
fn simulate(p: &Plan, stop: usize) -> Result<Camp> {
    ensure!(stop <= p.inputs.len(), "Count exceeds the plan length");
    let mut c = Camp::new(p.map.clone()).map_err(anyhow::Error::msg)?;
    for &input in &p.inputs[..stop] {
        c.apply(input);
    }
    Ok(c)
}

impl Village {
    fn replay(p: &Plan, n: usize, _late: bool) -> Result<Self> {
        #[cfg(alder_standalone)]
        if let Some(ticket) = Gpu::begin(_late) {
            let mut village = Self::new(simulate(p, n)?, n as u64)?;
            village.opening = Some(crate::gpu::Ready::prepare(ticket)?);
            return Ok(village);
        }
        Self::new(simulate(p, n)?, n as u64)
    }

    fn new(world: Camp, count: u64) -> Result<Self> {
        #[cfg(not(alder_standalone))]
        let terrain = alder::build(stream::load(stream::Scene::Camp)?.unwrap_or_default());
        #[cfg(alder_standalone)]
        let terrain = alder::build(Mesh::default());
        Ok(Self::with_terrain(world, count, terrain))
    }
    fn with_terrain(world: Camp, count: u64, mut terrain: Mesh) -> Self {
        terrain.cutaway = true;
        let props = props::lots(&world);
        let mut camera = Camera::new(View::Orbit);
        camera.radius = 4.1;
        camera.azimuth = if world.map().content == 1 {
            -2.62
        } else {
            0.26
        };
        camera.pitch = 0.594;
        let poses = std::array::from_fn(|i| Pose {
            yaw: [-1.44, 1.87, -2.29, 2.57][i],
            ..Pose::default()
        });
        Self {
            world,
            terrain,
            #[cfg(alder_standalone)]
            opening: None,
            props,
            camera,
            controls: Controls::empty(),
            #[cfg(alder_standalone)]
            menu: crate::player_services::Menu::silent(settings::BINDINGS).with_dialogue(
                M::Tale,
                &[
                    (
                        M::VoiceOne,
                        M::Telling {
                            actor: crate::game_text::Gender::Male,
                            count: 5,
                        },
                    ),
                    (M::VoiceTwo, M::Answer),
                ],
            ),
            poses,
            seat: 0,
            target: 0,
            item: 0,
            frames: 0,
            budget: 0,
            mode: Mode::Colour,
            help: false,
            paused: false,
            hide: false,
            inspecting: false,
            message: None,
            ttl: 0,
            count,
            script: None,
            record: None,
            host: None,
            #[cfg(alder_standalone)]
            link: None,
            full: false,
            #[cfg(alder_standalone)]
            fps: crate::lighting::get().fps,
            clock: 0,
            ready: 0,
        }
    }
    fn player(&self) -> Player {
        self.world.players()[self.seat]
    }
    fn actor(&self, i: usize) -> V {
        let at = alder::position(self.world.players()[i].at);
        let anim = self.poses[i];
        anim.from.blend(at, 1. - f32::from(anim.walk) / 6.)
    }
    fn focus(&self) -> V {
        self.actor(self.seat)
    }
    fn seconds(&self) -> f32 {
        (self.frames % 216000) as f32 / 60.
    }
    fn lens(&self, aspect: f32) -> Lens {
        let p = self.focus();
        if self.camera.view == View::Fixed {
            let away = V(0.05, 1., 0.46).unit();
            let eye = p + away * self.camera.radius * 2.53;
            let forward = -away;
            let right = forward.cross(Y).unit();
            Lens {
                eye,
                right,
                up: right.cross(forward),
                forward,
                aspect,
                focal: 1.92,
            }
        } else {
            let mut lens = self.camera.lens(p - Y * 0.666, p, aspect);
            let ground = alder::on(lens.eye.0, lens.eye.2).1 + 0.28;
            if lens.eye.1 < ground {
                lens.eye.1 = ground;
                lens.forward = (p + Y * 0.484 - lens.eye).unit();
                lens.right = lens.forward.cross(Y).unit();
                lens.up = lens.right.cross(lens.forward);
            }
            lens
        }
    }
    fn flash(&mut self, notice: impl Into<Notice>) {
        self.message = Some(notice.into());
        self.ttl = 145;
    }
    fn connected(&self) -> bool {
        #[cfg(alder_standalone)]
        {
            self.link.is_some()
        }
        #[cfg(not(alder_standalone))]
        {
            false
        }
    }
    fn racing(&self) -> bool {
        self.race().is_some()
    }
    fn race(&self) -> Option<store::session::Race> {
        #[cfg(alder_standalone)]
        {
            self.link.as_ref().and_then(|link| link.race)
        }
        #[cfg(not(alder_standalone))]
        {
            None
        }
    }
    fn watching(&self) -> bool {
        #[cfg(alder_standalone)]
        {
            self.link
                .as_ref()
                .is_some_and(|s| s.role == store::session::Role::Observer)
        }
        #[cfg(not(alder_standalone))]
        {
            false
        }
    }
    fn busy(&self) -> bool {
        #[cfg(alder_standalone)]
        if let Some(link) = &self.link {
            return link.busy();
        }
        self.host.as_ref().is_some_and(|h| h.busy)
    }
    fn install(&mut self, camp: Camp, cursor: u64) {
        if camp
            .nodes()
            .iter()
            .zip(self.world.nodes())
            .any(|(a, b)| a.remaining != b.remaining)
            || camp.buildings() != self.world.buildings()
        {
            self.props = props::lots(&camp);
        }
        for i in 0..4 {
            let old = self.world.players()[i].at;
            let new = camp.players()[i].at;
            if old != new {
                let from = self.actor(i);
                let delta = alder::position(new) - alder::position(old);
                self.poses[i] = Pose {
                    from,
                    walk: 6,
                    yaw: (-delta.0).atan2(-delta.2),
                    work: 0,
                };
            }
        }
        if self.player().at != camp.players()[self.seat].at {
            self.target = 0;
        }
        self.count = cursor;
        self.world = camp;
    }
    fn accept(&mut self, p: host::Published) {
        self.install(p.camp, p.cursor);
        self.feedback(p.input, &p.reply);
    }
    fn feedback(&mut self, input: Input, reply: &Reply) {
        if let Some(r) = reply.receipts.first() {
            #[cfg(alder_standalone)]
            if reply.status == Status::Committed {
                use crate::player_services::Cue;
                self.menu.cue(match r.effect {
                    Effect::Moved => Cue::Step,
                    Effect::Harvested { .. } | Effect::Transferred { .. } | Effect::Ate => {
                        Cue::Gather
                    }
                    Effect::Crafted(_) | Effect::Built(_) => Cue::Build,
                    Effect::Refused(_) => Cue::Warn,
                });
            }
            if !matches!(r.effect, Effect::Moved) {
                self.poses[r.request.id.0 as usize - 1].work = 21;
                self.flash(Notice::Effect(r.effect));
            }
        } else if !matches!(input, Input::Advance(_) | Input::Ack(_)) {
            self.flash(match reply.status {
                Status::Held | Status::Deferred => M::WaitRegion,
                Status::Backpressure => M::WaitReceipts,
                Status::Updated => M::Active,
                _ => M::Unavailable,
            });
        }
    }
    fn submit(&mut self, input: Input) -> Result<()> {
        if self.busy() {
            self.flash(if self.connected() {
                M::SendingOrder
            } else {
                M::TryLater
            });
            return Ok(());
        }
        #[cfg(alder_standalone)]
        if let Some(link) = &mut self.link {
            if let Some(race) = link.race
                && !matches!(input, Input::Issue(order) if race.allows(&self.world,order))
            {
                // The scoreboard already shows the live seat and winner state.
                if !race.running() {
                    return Ok(());
                }
                self.flash(
                    if matches!(
                        input,
                        Input::Issue(Request {
                            task: Task::Craft(Item::Axe),
                            ..
                        })
                    ) && self.player().pack[Item::Axe as usize] == 0
                        && !self.player().pack[Item::Timber as usize].is_multiple_of(2)
                    {
                        M::MoreTimber
                    } else {
                        M::RaceGoal
                    },
                );
                return Ok(());
            }
            return link.send(input);
        }
        if let Some(h) = self.host.as_mut() {
            return h.send(input);
        }
        let (camp, reply, inputs) = host::local(&self.world, input, self.script.is_none());
        if let Some(p) = self.record.as_mut() {
            let old = p.inputs.len();
            p.inputs.extend_from_slice(&inputs);
            if p.inputs.len() > MAX_ACTIONS || serde_json::to_vec(p)?.len() > MAX_BYTES {
                p.inputs.truncate(old);
                self.full = true;
                self.paused = true;
                return Ok(());
            }
        }
        self.accept(host::Published {
            input,
            reply,
            camp,
            cursor: self.count + inputs.len() as u64,
        });
        Ok(())
    }
    fn order(&mut self, task: Task) -> Result<()> {
        let Some(req) = self.world.next(self.player().id, task) else {
            self.flash(Notice::Blocked);
            return Ok(());
        };
        self.submit(Input::Issue(req))
    }
    fn next(&mut self) -> Result<()> {
        let Some(p) = &self.script else {
            return Ok(());
        };
        if let Some(&input) = p.inputs.get(self.count as usize) {
            self.submit(input)?;
        }
        if self.count >= self.script.as_ref().unwrap().inputs.len() as u64 {
            self.paused = true;
        }
        Ok(())
    }
    fn targets(&self) -> Vec<(u32, Cell)> {
        let at = self.player().at;
        let race = self.racing();
        let mut list: Vec<_> = self
            .world
            .nodes()
            .iter()
            .filter(|n| !race || matches!(n.source.item, Item::Timber | Item::Stone))
            .map(|n| (n.source.id, n.source.at))
            .chain(
                self.world
                    .buildings()
                    .iter()
                    .filter(|b| !race && b.kind == Structure::Storehouse)
                    .map(|b| (b.id, b.at)),
            )
            .chain(
                self.world
                    .players()
                    .iter()
                    .filter(|p| !race && p.id != self.player().id)
                    .map(|p| (p.id, p.at)),
            )
            .filter(|(_, p)| near(at, *p))
            .collect();
        list.sort_unstable_by_key(|&(id, p)| {
            let dx = p[0].abs_diff(at[0]);
            let dz = p[1].abs_diff(at[1]);
            (id < 100, dx * dx + dz * dz, id)
        });
        list
    }
    fn selected(&self) -> Option<(u32, Cell)> {
        let list = self.targets();
        list.get(self.target % list.len().max(1)).copied()
    }
    fn interact(&mut self, key: Key) -> Result<()> {
        let Some((id, _)) = self.selected() else {
            self.flash(M::NoTarget);
            return Ok(());
        };
        let item = ITEMS[self.item];
        match key {
            Key::KeyE if (100..FIRST_BUILDING).contains(&id) => self.order(Task::Gather(id)),
            Key::KeyT if !(100..FIRST_BUILDING).contains(&id) => self.order(Task::Give {
                to: id,
                item,
                count: 1,
            }),
            Key::KeyR if id >= FIRST_BUILDING => self.order(Task::Take {
                from: id,
                item,
                count: 1,
            }),
            _ => {
                self.flash(Notice::Choose);
                Ok(())
            }
        }
    }
    fn site(&self) -> Option<Cell> {
        let front = (-Z).offset(if self.camera.view == View::Fixed {
            0.
        } else {
            self.camera.azimuth
        });
        let p = self.player().at;
        let point = [
            p[0].checked_add_signed((front.0 * 5.).round() as i16)?,
            p[1].checked_add_signed((front.2 * 5.).round() as i16)?,
        ];
        point.into_iter().all(|n| n < 2 * SIDE).then_some(point)
    }
    fn build(&mut self, kind: Structure) -> Result<()> {
        if let Some(at) = self.site() {
            self.order(Task::Build { kind, at })
        } else {
            self.flash(M::Bounds);
            Ok(())
        }
    }
    fn step(&mut self) -> Result<()> {
        self.frames = self.frames.wrapping_add(1);
        self.ttl = self.ttl.saturating_sub(1);
        for pose in &mut self.poses {
            pose.walk = pose.walk.saturating_sub(1);
            pose.work = pose.work.saturating_sub(1);
        }
        if self.script.is_some() {
            if self.frames % 30 == 1 {
                self.next()?;
            }
            return Ok(());
        }
        if self.watching() {
            return Ok(());
        }
        if !self.connected() {
            self.clock = (self.clock + 1).min(60);
        }
        self.ready = self.ready.saturating_sub(1);
        if self.busy() {
            return Ok(());
        }
        if self.clock == 60 {
            self.clock = 0;
            self.submit(Input::Advance(60))?;
        } else if self.ready == 0 {
            let d = self.controls.input(self.camera);
            if d.x != 0 || d.z != 0 {
                self.order(Task::Walk([d.x, d.z]))?;
                self.ready = 6;
            }
        }
        Ok(())
    }
    fn frame<R>(
        &self,
        mode: Mode,
        lens: Lens,
        markers: bool,
        hud: bool,
        draw: impl FnOnce(&Frame<'_>) -> Result<R>,
    ) -> Result<R> {
        self.frame_at(mode, lens, markers, hud, [1280, 720], draw)
    }

    fn frame_at<R>(
        &self,
        mode: Mode,
        lens: Lens,
        markers: bool,
        hud: bool,
        size: [u32; 2],
        draw: impl FnOnce(&Frame<'_>) -> Result<R>,
    ) -> Result<R> {
        let moving = props::compose(self, mode, markers);
        #[cfg(alder_standalone)]
        let hud = hud && !self.menu.visible();
        let overlay = if hud && !self.hide && !crate::lighting::get().clean && mode != Mode::Depth {
            panel::draw(self, lens, size).0
        } else {
            vec![]
        };
        draw(&Frame {
            #[cfg(alder_standalone)]
            settings: self.menu.visible().then_some(&self.menu),
            lens,
            focus: self.focus(),
            seconds: self.seconds(),
            mode,
            moving: &moving,
            overlay: &overlay,
        })
    }
}

impl Screen for Village {
    #[cfg(alder_standalone)]
    fn open_device(&mut self, window: std::sync::Arc<winit::window::Window>) -> Result<Gpu> {
        Gpu::window(window, &self.terrain, self.opening.take())
    }
    #[cfg(alder_standalone)]
    fn playback(&self) -> Option<shell::Playback> {
        Some(shell::Playback {
            fps: self.fps,
            paused: self.paused && !self.busy(),
        })
    }
    #[cfg(alder_standalone)]
    fn finish(&mut self, gpu: &Gpu) -> Result<()> {
        gpu.finish()
    }
    fn title(&self) -> &'static str {
        "Taktvale  |  Alder Reach"
    }
    fn tick(&self) -> u32 {
        self.frames
    }
    fn controls(&mut self) -> &mut Controls {
        &mut self.controls
    }
    fn camera(&mut self) -> &mut Camera {
        &mut self.camera
    }
    fn geometry(&self) -> &Mesh {
        &self.terrain
    }
    #[cfg(alder_standalone)]
    fn menu(&mut self) -> &mut crate::player_services::Menu {
        &mut self.menu
    }
    #[cfg(alder_standalone)]
    fn blur(&mut self) {
        self.controls = Controls::empty();
        self.menu.blur();
    }
    #[cfg(alder_standalone)]
    fn service_due(&self) -> bool {
        self.connected() || self.busy()
    }
    #[cfg(alder_standalone)]
    fn settings_open(&self) -> bool {
        self.menu.visible()
    }
    #[cfg(alder_standalone)]
    fn translate(&mut self, key: Key, pressed: bool) -> Option<Key> {
        let visible = self.menu.visible();
        let action = self.menu.input(key, pressed);
        if self.menu.visible() != visible {
            self.blur();
        }
        action
    }
    fn button(&mut self, key: Key) -> Result<()> {
        match key {
            #[cfg(alder_standalone)]
            Key::F11 => {
                self.fps = match self.fps {
                    Some(30) => Some(60),
                    Some(60) => Some(120),
                    Some(120) => None,
                    _ => Some(30),
                };
            }
            Key::KeyP if !self.full => self.paused = !self.paused,
            Key::KeyC => {
                self.camera.view = if self.camera.view == View::Orbit {
                    View::Fixed
                } else {
                    View::Orbit
                }
            }
            Key::F1 => self.hide = !self.hide,
            Key::KeyH => {
                self.help = !self.help;
                self.hide = false;
            }
            Key::F2 => {
                self.mode = if self.mode == Mode::Depth {
                    Mode::Colour
                } else {
                    Mode::Depth
                }
            }
            Key::F3 => {
                self.mode = if self.mode == Mode::Contact {
                    Mode::Colour
                } else {
                    Mode::Contact
                }
            }
            Key::Digit1 | Key::Digit2 | Key::Digit3 | Key::Digit4
                if self.connected() && !self.watching() =>
            {
                self.flash(Notice::Joined(self.seat + 1));
            }
            Key::Digit1 | Key::Digit2 | Key::Digit3 | Key::Digit4 => {
                self.seat = match key {
                    Key::Digit1 => 0,
                    Key::Digit2 => 1,
                    Key::Digit3 => 2,
                    _ => 3,
                };
                self.target = 0;
            }
            Key::KeyQ => self.target = (self.target + 1) % self.targets().len().max(1),
            Key::Tab if !self.racing() => self.item = (self.item + 1) % ITEMS.len(),
            Key::Period if self.paused && self.script.is_some() => {
                self.next()?;
                for p in &mut self.poses {
                    p.walk = 0;
                }
            }
            _ if self.script.is_some() || self.paused || self.watching() => {}
            Key::KeyJ if self.connected() => self.flash(M::HostTime),
            Key::KeyE | Key::KeyR | Key::KeyT => self.interact(key)?,
            Key::KeyF => self.order(Task::Eat)?,
            Key::KeyB => self.order(Task::Craft(Item::Board))?,
            Key::KeyX => self.order(Task::Craft(Item::Axe))?,
            Key::KeyV => self.build(Structure::Storehouse)?,
            Key::KeyG => self.build(Structure::Hearth)?,
            Key::KeyN => self.build(Structure::Cabin)?,
            Key::KeyJ => self.submit(Input::Advance(600))?,
            Key::KeyU => {
                if let Some(i) = self
                    .world
                    .regions()
                    .iter()
                    .position(|r| r.mode == taktvale_action::camp::Mode::Unloaded)
                {
                    self.submit(Input::Set {
                        chunk: i as u8,
                        mode: taktvale_action::camp::Mode::Active,
                    })?;
                } else {
                    self.flash(M::Loaded);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn update(&mut self, dt: Duration) -> Result<()> {
        #[cfg(alder_standalone)]
        self.poll_link()?;
        if let Some(h) = &mut self.host
            && let Some(p) = h.poll()?
        {
            self.accept(p);
        }
        if !self.paused {
            self.budget += dt.as_nanos().min(250_000_000) as u64 * 60;
            while self.budget >= 1_000_000_000 && !self.paused {
                self.budget -= 1_000_000_000;
                self.step()?;
            }
        }
        if self.paused {
            self.budget = 0;
        }
        Ok(())
    }
    fn present(&self, gpu: &Gpu) -> Result<bool> {
        self.frame_at(
            self.mode,
            self.lens(gpu.aspect()),
            !crate::lighting::get().clean,
            true,
            #[cfg(alder_standalone)]
            gpu.dimensions(),
            #[cfg(not(alder_standalone))]
            [1280, 720],
            |f| gpu.present(f),
        )
    }
}

fn launch(mut g: Village, smoke: bool, record: Option<&Path>) -> Result<()> {
    if smoke {
        g.paused = true;
    }
    #[cfg(alder_standalone)]
    if !smoke {
        g.menu.start("alder-reach.json", g.connected());
    }
    #[cfg(alder_standalone)]
    if let Some(opening) = &mut g.opening {
        opening.start_window_queue();
    }
    let mut g = shell::run(g, smoke)?;
    if let Some(host) = &mut g.host
        && let Some(result) = host.finish()?
    {
        g.accept(result);
    }
    #[cfg(alder_standalone)]
    if let Some(mut link) = g.link.take() {
        let last = link.finish()?;
        println!(
            "{}",
            serde_json::json!({"role":link.role,"current":last.view()})
        );
        return Ok(());
    }
    if let (Some(path), Some(plan)) = (record, g.record.as_ref()) {
        let bytes = serde_json::to_vec(plan)?;
        let parsed = Plan::read(&bytes).map_err(anyhow::Error::msg)?;
        ensure!(
            simulate(&parsed, parsed.inputs.len())? == g.world,
            "Recorded plan diverged"
        );
        let mut out = File::create_new(path)?;
        out.write_all(&bytes)?;
        out.sync_all()?;
    }
    println!(
        "{}",
        serde_json::json!({"cursor":g.count,"world":g.world.view()})
    );
    Ok(())
}

fn durable(store: Store) -> Result<()> {
    let mut g = Village::new(store.camp().clone(), store.cursor())?;
    g.host = Some(host::Host::start(store)?);
    g.paused = true;
    launch(g, false, None)
}

#[cfg(alder_standalone)]
fn startup(args: &[String]) -> Result<()> {
    use crate::gpu::{H, W};
    let (probe, args) = crate::startup::Probe::parse(args)?;
    let p = starting(args)?;
    let mut g = Village::replay(&p, p.inputs.len(), probe.late)?;
    if probe.present
        && let Some(opening) = &mut g.opening
    {
        opening.start_window_queue();
    }
    let report = probe.run([W,H], |window, clock| {
        let present = window.is_some();
        let (gpu, setup) = Gpu::start(window, &g.terrain, [W,H], g.opening.take())?;
        let look = crate::lighting::get();
        let render = g.frame(g.mode, g.lens(gpu.aspect()), !look.clean, true, |frame| {
            gpu.opening(frame, present, setup, clock)
        })?;
        let state = serde_json::json!({"cursor":g.count,"world":g.world.view(),"presentation":look.record(),"geometry":gpu.stream_view()});
        Ok((state, render))
    })?;
    println!("{report}");
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    match args {
        #[cfg(alder_standalone)]
        [op, rest @ ..] if op == "startup" => startup(rest),
        #[cfg(alder_standalone)]
        [op, addr, seat] if op == "join" || op == "join-smoke" => {
            online::join(addr, seat, op == "join-smoke")
        }
        #[cfg(alder_standalone)]
        [op, addr, path, rest @ ..] if op == "host" || op == "host-smoke" => {
            online::host(addr, path, Some(rest), op == "host-smoke")
        }
        #[cfg(alder_standalone)]
        [op, addr, path] if op == "rehost" => online::host(addr, path, None, false),
        [op] if op == "fair" => {
            print!("{FAIR}");
            Ok(())
        }
        [op, rest @ ..]
            if op == "play"
                || op == "demo"
                || op == "smoke" && (cfg!(alder_standalone) || rest.is_empty()) =>
        {
            let demo = op == "demo" || op == "smoke" && !cfg!(alder_standalone);
            let p = if demo { plan(rest)? } else { starting(rest)? };
            let n = if demo { 0 } else { p.inputs.len() };
            let mut g = Village::replay(&p, n, false)?;
            if demo {
                g.script = Some(p);
            }
            launch(g, op == "smoke", None)
        }
        [op, path, rest @ ..] if op == "record" => {
            let p = starting(rest)?;
            ensure!(
                !Path::new(path).try_exists()?,
                "Provide a new recording file"
            );
            let n = p.inputs.len();
            let mut g = Village::replay(&p, n, false)?;
            g.record = Some(p);
            g.paused = true;
            launch(g, false, Some(Path::new(path)))
        }
        [op, path, rest @ ..] if op == "new" => {
            let p = starting(rest)?;
            let mut store = Store::create(Path::new(path), p.map.clone())?;
            store.run_plan(&p, p.inputs.len())?;
            durable(store)
        }
        [op, path] if op == "resume" => durable(Store::open(Path::new(path))?),
        _ => still::run(args),
    }
}
