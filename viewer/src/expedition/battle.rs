pub(crate) mod arena;
pub(crate) mod beast;
mod benchmark;
mod cues;
mod kinetics;
pub(crate) mod models;
mod numbers;
mod online;
mod space;
mod still;
mod streak;
mod tells;
#[cfg(test)]
mod tests;
use crate::{
    Controls,
    gpu::{Frame, Gpu, Mode},
    math::*,
    mesh::Mesh,
    shell::{self, Screen},
};
use anyhow::{Result, bail, ensure};
use online::{Message, Net, Role};
use std::{fs::File, io::Read, path::Path, time::Duration};
use taktvale_action::{
    hunt::{Button, Check, Command, MAX_BYTES, Orders, SAMPLE, Script},
    party::Timeline,
};
use winit::keyboard::KeyCode as Key;

use space::{aim, units};

fn setup(file: Option<&str>) -> Result<Script> {
    if let Some(path) = file {
        let mut data = vec![];
        File::open(path)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut data)?;
        Ok(Script::read(&data)?)
    } else {
        Ok(Script::read(SAMPLE.as_bytes())?)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum LinkState {
    Local,
    Waiting,
    Host,
    Guest,
    Ended,
    Finished,
}

struct Battle {
    timeline: Timeline,
    tape: Option<Timeline>,
    net: Option<Net>,
    network_state: LinkState,
    failure: Option<String>,
    slot: usize,
    controls: Controls,
    camera: Camera,
    locked: bool,
    mode: Mode,
    paused: bool,
    demo: bool,
    automated: bool,
    primary: bool,
    queued: Button,
    budget: u64,
    hud: u8,
    scenery: Mesh,
    effects: Vec<models::Effect>,
    trails: [streak::Trail; 4],
    stride: [f32; 4],
}

impl Battle {
    fn new(spec: Script) -> Result<Self> {
        Ok(Self {
            timeline: Timeline::new(spec)?,
            tape: None,
            net: None,
            network_state: LinkState::Local,
            failure: None,
            slot: 0,
            controls: Controls::empty(),
            camera: Self::orbit(),
            locked: true,
            mode: Mode::Colour,
            paused: false,
            demo: false,
            automated: false,
            primary: false,
            queued: Button::Wait,
            budget: 0,
            hud: 0,
            scenery: arena::make()?,
            effects: Vec::new(),
            trails: Default::default(),
            stride: [0.; 4],
        })
    }
    fn orbit() -> Camera {
        let mut c = Camera::new(View::Orbit);
        c.pitch = 0.228;
        c.radius = 8.75;
        c.azimuth = 0.21;
        c
    }
    fn load(&mut self, record: Timeline, resume: bool) -> Result<()> {
        ensure!(record.boundary() != 0, "Empty recording");
        if resume {
            ensure!(!record.complete(), "Recording has no remaining ticks");
            for t in 0..record.boundary() {
                self.apply(record.orders(t)?)?;
            }
            ensure!(
                record.fingerprint() == self.timeline.fingerprint(),
                "Resume differs from recording"
            );
        } else {
            self.tape = Some(record);
        }
        Ok(())
    }
    fn reset(&mut self, demo: bool) -> Result<()> {
        self.timeline = Timeline::new(self.timeline.hunt().script().clone())?;
        self.budget = 0;
        self.demo = demo;
        self.paused = false;
        self.stride = [0.; 4];
        self.effects.clear();
        self.trails = Default::default();
        self.blur();
        if !demo {
            self.tape = None;
        }
        Ok(())
    }
    fn display_tick(&self) -> u32 {
        self.timeline.boundary().saturating_sub(1)
    }
    fn at(&self) -> V {
        units(
            self.timeline.hunt().state().members[self.slot]
                .body
                .feet()
                .world(),
        )
    }
    fn centre(&self) -> V {
        units(self.timeline.hunt().state().boss.at)
    }
    fn face_enemy(&mut self) {
        let d = self.at() - self.centre();
        if d.length() > 0.3 {
            self.camera.azimuth = d.0.atan2(d.2) + 0.39;
        }
    }
    fn lens(&self, aspect: f32) -> Lens {
        let p = self.at();
        let point = if self.camera.view == View::Orbit {
            p.blend(
                self.centre(),
                0.156f32.min(1.2 / (p - self.centre()).length().max(1.)),
            ) + Y * 0.65
        } else {
            p
        };
        let mut camera = self.camera;
        if camera.view == View::Fixed {
            camera.eye = V(3., 24., 28.);
            camera.view = View::Free;
            camera.pitch = 0.69;
            camera.azimuth = 0.106;
        }
        let solids = self.timeline.hunt().space().solids();
        let lens = camera
            .lens(point, V::default(), aspect)
            .avoid(camera, point, [0; 3], solids);
        if camera.view == View::Orbit && (lens.eye - (point + Y * 1.15)).length() < 4.2 {
            // Raise the camera inside the ring when a railing cuts the orbit short.
            camera.pitch = 1.46;
            camera.radius = 6.;
            return camera.lens(p, V::default(), aspect);
        }
        lens
    }
    fn held(&mut self) -> Command {
        let motion = self.controls.input(self.camera);
        if self.camera.view == View::Free {
            return Command::default();
        }
        let held = |code| self.controls.keys.contains(&code);
        let button = if held(Key::KeyK) {
            Button::Heavy
        } else if held(Key::KeyJ) || self.primary {
            Button::Light
        } else {
            Button::Wait
        };
        Command {
            x: motion.x,
            z: motion.z,
            button,
        }
    }
    fn apply(&mut self, orders: Orders) -> Result<()> {
        let before = self.timeline.hunt().state().members;
        let checks = self.timeline.commit_inspected(orders)?;
        for (i, m) in self.timeline.hunt().state().members.iter().enumerate() {
            let d = units(m.body.feet().world()) - units(before[i].body.feet().world());
            let step = d.0.hypot(d.2);
            self.stride[i] = models::stride(self.stride[i], step);
        }
        if self.locked && self.camera.view == View::Orbit {
            self.face_enemy();
        }
        self.highlight(&checks);
        Ok(())
    }
    fn finished(&self) -> bool {
        self.timeline.complete()
            || self
                .tape
                .as_ref()
                .is_some_and(|t| t.boundary() <= self.timeline.boundary())
    }
    fn step(&mut self) -> Result<()> {
        if self.finished() {
            self.paused = true;
            return Ok(());
        }
        let mut orders = if let Some(t) = &self.tape {
            t.orders(self.timeline.boundary())?
        } else {
            self.timeline.hunt().scripted()
        };
        if !self.demo && self.tape.is_none() && orders.online[self.slot] {
            let mut command = self.held();
            if self.queued != Button::Wait {
                command.button = std::mem::take(&mut self.queued)
            }
            orders.commands[self.slot] = command;
        } else {
            self.queued = Button::Wait;
        }
        self.apply(orders)?;
        if self.finished() {
            self.paused = true;
        }
        Ok(())
    }
    fn connection_over(&self) -> bool {
        matches!(self.network_state, LinkState::Ended | LinkState::Finished)
    }
    fn online(&mut self) -> Result<()> {
        if self.connection_over() {
            return Ok(());
        }
        let held = self.held();
        self.net
            .as_ref()
            .unwrap()
            .input(held, std::mem::take(&mut self.queued));
        for _ in 0..512 {
            let Some(msg) = self.net.as_ref().unwrap().receive()? else {
                break;
            };
            match msg {
                Message::State(state) => {
                    self.network_state = state;
                    if state == LinkState::Finished {
                        ensure!(
                            self.timeline.complete(),
                            "Display ended before the final turn"
                        );
                        break;
                    }
                }
                Message::Failure(err) => {
                    eprintln!("Party ended: {err}");
                    self.failure = Some(err);
                    self.network_state = LinkState::Ended;
                    break;
                }
                Message::Turn(t, orders) => {
                    ensure!(t == self.timeline.boundary(), "Skipped a display tick");
                    self.apply(orders)?;
                }
                Message::Check(t, digest) => {
                    ensure!(
                        t == self.timeline.boundary() && self.timeline.fingerprint() == digest,
                        "Displayed combat differs from party"
                    );
                }
            }
        }
        Ok(())
    }
    fn render<T>(
        &self,
        mode: Mode,
        aspect: f32,
        f: impl FnOnce(Frame<'_>) -> Result<T>,
    ) -> Result<T> {
        let lens = self.lens(aspect);
        let overlay = self.overlay(lens, mode);
        let moving = self.bodies(mode);
        f(Frame {
            lens,
            focus: V::default(),
            seconds: self.timeline.boundary() as f32 / 60.,
            mode,
            moving: &moving,
            overlay: &overlay.0,
        })
    }
    fn switch_view(&mut self) {
        self.camera = match self.camera.view {
            View::Orbit => Camera::new(View::Fixed),
            View::Fixed => {
                let mut c = Camera::new(View::Free);
                c.eye = self.at() + V(4., 5., 8.);
                c.azimuth = 0.46;
                c.pitch = 0.42;
                c
            }
            View::Free => Self::orbit(),
        };
        self.locked = self.camera.view == View::Orbit;
        if self.locked {
            self.face_enemy()
        }
    }
}

impl Screen for Battle {
    fn title(&self) -> &'static str {
        "Taktvale  /  Bellback at Reed Hollow"
    }
    fn controls(&mut self) -> &mut Controls {
        &mut self.controls
    }
    fn camera(&mut self) -> &mut Camera {
        &mut self.camera
    }
    fn geometry(&self) -> &Mesh {
        &self.scenery
    }
    fn tick(&self) -> u32 {
        self.timeline.boundary()
    }
    fn hidden(&self) -> bool {
        self.automated
    }
    fn background(&self) -> bool {
        self.net.is_some()
    }
    fn finished_run(&self) -> bool {
        self.automated && self.connection_over()
    }
    fn blur(&mut self) {
        self.controls = Controls::empty();
        self.primary = false;
        self.queued = Button::Wait;
        if let Some(n) = &self.net {
            n.blur();
        }
    }
    fn drag(&mut self, x: f32, y: f32) {
        self.locked = false;
        self.camera.orbit(x, y);
    }
    fn primary(&mut self, pressed: bool) {
        self.primary = pressed;
        if pressed && self.camera.view != View::Free {
            self.queued = Button::Light;
        }
    }
    fn button(&mut self, key: Key) -> Result<()> {
        let local = self.net.is_none();
        match key {
            Key::KeyC => {
                self.queued = Button::Wait;
                self.switch_view();
            }
            Key::KeyF => {
                self.camera = Self::orbit();
                self.locked = true;
                self.face_enemy();
            }
            Key::KeyH => self.hud = (self.hud + 1) % 3,
            Key::F1 => self.mode = Mode::Colour,
            Key::F2 => self.mode = Mode::Depth,
            Key::F3 => self.mode = Mode::Contact,
            Key::KeyP if local => self.reset(true)?,
            Key::KeyR if local => self.reset(false)?,
            Key::Tab if local => {
                self.budget = 0;
                self.paused = !self.paused;
            }
            Key::KeyN if local && self.paused => self.step()?,
            Key::Digit1 | Key::Digit2 | Key::Digit3 | Key::Digit4 if local => {
                self.slot = match key {
                    Key::Digit2 => 1,
                    Key::Digit3 => 2,
                    Key::Digit4 => 3,
                    _ => 0,
                };
                if self.locked {
                    self.face_enemy();
                }
            }
            _ if self.camera.view != View::Free => {
                self.queued = match key {
                    Key::KeyJ => Button::Light,
                    Key::KeyK => Button::Heavy,
                    Key::ShiftLeft | Key::ShiftRight => Button::Dodge,
                    Key::Space => Button::Jump,
                    _ => self.queued,
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn update(&mut self, elapsed: Duration) -> Result<()> {
        let dt = elapsed.min(Duration::from_millis(250));
        let turn = f32::from(self.controls.axis(Key::KeyE, Key::KeyQ));
        if self.camera.view == View::Free {
            let (x, z) = self.controls.axes();
            let lens = self.lens(1.);
            let offset = lens.right * f32::from(x) - lens.forward * f32::from(z) + Y * turn;
            self.camera.eye = self.camera.eye + offset.unit() * (dt.as_secs_f32() * 11.);
        } else if turn != 0. && self.camera.view == View::Orbit {
            self.drag(turn * dt.as_secs_f32() * 1.93, 0.);
        }
        if self.net.is_some() {
            return self.online();
        }
        if !self.paused {
            self.budget += dt.as_nanos() as u64 * 60;
            while self.budget >= 1_000_000_000 && !self.paused {
                self.budget -= 1_000_000_000;
                self.step()?;
            }
        }
        Ok(())
    }
    fn present(&self, gpu: &Gpu) -> Result<bool> {
        self.render(self.mode, gpu.aspect(), |f| gpu.present(&f))
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let mut opts = args;
    let mut role = None;
    let mut slot = 0usize;
    let mut source = None;
    let mut record = None;
    let mut replay = None;
    let mut resume = None;
    let mut capture = None;
    let mut plan = None;
    let mut demo = false;
    let mut smoke = false;
    let mut autoplay = false;
    let mut seat_set = false;
    match args {
        [op, rest @ ..] if op == "cues" => return cues::run(rest),
        [op, n] if op == "benchmark" => return benchmark::run(n.parse()?),
        [op, a, b] if op == "compare" => return still::compare(Path::new(a), Path::new(b), false),
        [op, flag, a, b] if op == "compare" && flag == "--portable" => {
            return still::compare(Path::new(a), Path::new(b), true);
        }
        [op, port, n, rest @ ..] if op == "host" || op == "join" => {
            let port = port.parse::<u16>()?;
            let n = n.parse::<u8>()?;
            ensure!(port != 0, "Expected a nonzero loopback port");
            role = if op == "host" {
                ensure!((2..=4).contains(&n), "Expected 2 through 4 human seats");
                Some(Role::Host { port, seats: n })
            } else {
                ensure!(n < 4, "Expected zero-based slot 0 through 3");
                slot = n as usize;
                Some(Role::Guest { port, slot: n })
            };
            opts = rest;
        }
        [op, tick, path, dir, rest @ ..] if op == "shots" => {
            plan = Some(crate::director::Plan::read(Path::new(path))?);
            capture = Some((tick.parse::<u32>()?, Path::new(dir)));
            demo = true;
            opts = rest;
        }
        [op, tick, dir, rest @ ..] if op == "capture" => {
            capture = Some((tick.parse::<u32>()?, Path::new(dir)));
            demo = true;
            opts = rest;
        }
        [op, rest @ ..] if op == "demo" => {
            demo = true;
            opts = rest;
        }
        [op, path, rest @ ..] if op == "replay" => {
            demo = true;
            replay = Some(Path::new(path));
            opts = rest;
        }
        [op, path, rest @ ..] if op == "resume" => {
            resume = Some(Path::new(path));
            opts = rest;
        }
        [op] if op == "smoke" => {
            smoke = true;
            opts = &[];
        }
        _ => {}
    }
    while !opts.is_empty() {
        if opts[0] == "--autoplay" && role.is_some() && !autoplay {
            autoplay = true;
            opts = &opts[1..];
            continue;
        }
        let [flag, value, rest @ ..] = opts else {
            bail!("Expected --scene FILE, --seat N, --record FILE or --replay FILE")
        };
        match flag.as_str() {
            "--scene" if source.is_none() && replay.is_none() && resume.is_none() => {
                source = Some(value.as_str())
            }
            "--seat" if role.is_none() && !seat_set => {
                seat_set = true;
                slot = value.parse()?;
                ensure!(slot < 4, "Expected seat 0 through 3");
            }
            "--record" if record.is_none() && capture.is_none() => {
                let p = Path::new(value);
                ensure!(!p.try_exists()?, "Recording needs a new destination");
                record = Some(p);
            }
            "--replay" if capture.is_some() && source.is_none() && replay.is_none() => {
                replay = Some(Path::new(value))
            }
            _ => bail!("Unknown or conflicting hunt option {flag}"),
        }
        opts = rest;
    }
    let loaded = replay.or(resume).map(Timeline::load).transpose()?;
    let spec = if let Some(t) = &loaded {
        t.hunt().script().clone()
    } else {
        setup(source)?
    };
    let mut game = Battle::new(spec.clone())?;
    game.slot = slot;
    game.demo = demo;
    if let Some(loaded) = loaded {
        game.load(loaded, resume.is_some())?;
    }
    game.face_enemy();
    if let Some((tick, dir)) = capture {
        return still::save(game, tick, dir, plan);
    }
    if let Some(r) = role {
        game.automated = autoplay;
        game.net = Some(Net::start(spec, r, autoplay));
        game.network_state = LinkState::Waiting;
    }
    let game = shell::run(game, smoke)?;
    if let Some(path) = record {
        ensure!(game.timeline.boundary() > 0, "No committed turns to save");
        game.timeline.save(path)?;
        println!(
            "{}",
            serde_json::json!({"trace":game.timeline.digest(),"summary":game.timeline.summary()})
        );
    }
    if let Some(reason) = game.failure {
        bail!("Party connection ended: {reason}")
    }
    Ok(())
}

impl Battle {
    pub(super) fn highlight(&mut self, checks: &[Check]) {
        let tick = self.display_tick();
        let h = self.timeline.hunt();
        models::update(h, tick, checks, &mut self.effects, &mut self.trails);
    }
    pub(super) fn bodies(&self, mode: Mode) -> Mesh {
        self.compose(mode, true)
    }
    pub(super) fn compose(&self, mode: Mode, markers: bool) -> Mesh {
        models::Team {
            hunt: self.timeline.hunt(),
            stride: self.stride,
            trails: &self.trails,
            effects: &self.effects,
            slot: self.slot,
        }
        .compose(
            mode,
            markers,
            models::GuardianPose::default(),
            kinetics::Style::default(),
        )
    }
}
