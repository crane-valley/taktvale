mod actors;
mod capture;
mod gpu;
mod hud;
mod math;
mod mesh;
mod play;
mod record;
mod world;

use anyhow::{Context, Result, bail, ensure};
use gpu::{Frame, Gpu, Mode};
use math::{Camera, View, Y, metres};
use play::Play;
use std::{
    collections::BTreeSet,
    fs::File,
    io::Read,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use taktvale_action::{
    room3::{MAX_BYTES, Room, SAMPLE},
    space3::Input,
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode as Key, PhysicalKey},
    window::{Window, WindowId},
};
use world::Stage;

fn room(file: &[String]) -> Result<Room> {
    let mut bytes = Vec::new();
    match file {
        [] => return Ok(Room::read(SAMPLE.as_bytes())?),
        [path] => {
            File::open(path)?
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
        }
        _ => bail!("Expected at most one scene file"),
    }
    Ok(Room::read(&bytes)?)
}

struct Controls {
    keys: BTreeSet<Key>,
    jump: bool,
    drag: bool,
    cursor: Option<(f64, f64)>,
}
impl Controls {
    fn empty() -> Self {
        Self {
            keys: BTreeSet::new(),
            jump: false,
            drag: false,
            cursor: None,
        }
    }
    fn axis(&self, plus: Key, minus: Key) -> i8 {
        i8::from(self.keys.contains(&plus)) - i8::from(self.keys.contains(&minus))
    }
    fn axes(&self) -> (i8, i8) {
        let x = self.axis(Key::KeyD, Key::KeyA) + self.axis(Key::ArrowRight, Key::ArrowLeft);
        let z = self.axis(Key::KeyS, Key::KeyW) + self.axis(Key::ArrowDown, Key::ArrowUp);
        (x.clamp(-1, 1), z.clamp(-1, 1))
    }
    fn input(&mut self, camera: Camera) -> Input {
        let jump = std::mem::take(&mut self.jump);
        if camera.view == View::Free {
            return Input::default();
        }
        let (x, z) = self.axes();
        let dir = math::V(x as f32, 0., z as f32);
        let local = if camera.view == View::Orbit {
            dir.unit().offset(camera.azimuth)
        } else {
            dir
        };
        let quantize = |v: f32| {
            if v.abs() < 0.382684 {
                0
            } else {
                v.signum() as i8
            }
        };
        Input {
            x: quantize(local.0),
            z: quantize(local.2),
            jump,
        }
    }
}

struct Game {
    room: Room,
    stage: Stage,
    play: Play,
    camera: Camera,
    mode: Mode,
    paused: bool,
    route: bool,
    hud: u8,
    controls: Controls,
    budget: u64,
    recording: Option<record::Tape>,
}

impl Game {
    fn new(room: Room) -> Self {
        let stage = Stage::build(&room);
        let play = Play::new(&room);
        Self {
            room,
            stage,
            play,
            camera: Camera::new(View::Orbit),
            mode: Mode::Colour,
            paused: false,
            route: false,
            hud: 0,
            controls: Controls::empty(),
            budget: 0,
            recording: None,
        }
    }
    fn reset(&mut self, route: bool) {
        self.play = Play::new(&self.room);
        self.controls = Controls::empty();
        self.paused = self.recording.is_some();
        if self.recording.is_some() {
            self.recording = Some(record::Tape::default());
        }
        self.route = route;
        self.budget = 0;
    }
    fn step(&mut self) -> Result<()> {
        let input = if self.route {
            let Some(&i) = self.room.inputs().get(self.play.state().tick as usize) else {
                self.paused = true;
                return Ok(());
            };
            i
        } else {
            self.controls.input(self.camera)
        };
        if let Some(tape) = &mut self.recording
            && !tape.push(input)
        {
            self.paused = true;
            return Ok(());
        }
        self.play.step(&self.room, input)?;
        if self.recording.as_ref().is_some_and(record::Tape::full) {
            self.paused = true;
        }
        if self.route && self.play.state().tick as usize == self.room.inputs().len() {
            self.paused = true;
        }
        Ok(())
    }
    fn focus(&self) -> math::V {
        metres(self.play.state().body.feet().world(), self.stage.origin)
    }
    fn button(&mut self, key: Key) -> Result<()> {
        match key {
            Key::KeyC => {
                let next = match self.camera.view {
                    View::Orbit => View::Fixed,
                    View::Fixed => View::Free,
                    View::Free => View::Orbit,
                };
                if next == View::Free {
                    self.camera = Camera::new(View::Free);
                    self.camera.eye = self.focus() + math::V(3.1, 4.4, 6.6);
                    self.camera.pitch = 0.44;
                } else {
                    self.camera = Camera::new(next);
                }
            }
            Key::KeyH => self.hud = (self.hud + 1) % 3,
            Key::F1 => self.mode = Mode::Colour,
            Key::F2 => self.mode = Mode::Depth,
            Key::F3 => self.mode = Mode::Contact,
            Key::KeyP if self.recording.is_none() => self.reset(true),
            Key::KeyR => self.reset(false),
            Key::Space if !self.route => self.controls.jump = true,
            Key::Tab => {
                self.paused = !self.paused;
                self.budget = 0;
            }
            Key::KeyN if self.paused => self.step()?,
            _ => {}
        }
        Ok(())
    }
    fn update(&mut self, elapsed: Duration) -> Result<()> {
        let dt = elapsed.min(Duration::from_millis(250));
        let turn = f32::from(self.controls.axis(Key::KeyE, Key::KeyQ));
        if self.camera.view == View::Free {
            let lens = self.camera.lens(self.focus(), self.stage.focus, 1.);
            let (x, z) = self.controls.axes();
            let delta = lens.right * f32::from(x) - lens.forward * f32::from(z) + Y * turn;
            self.camera.eye = self.camera.eye + delta.unit() * (10. * dt.as_secs_f32());
        } else if self.camera.view == View::Orbit {
            self.camera.orbit(turn * dt.as_secs_f32() * 1.84, 0.);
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
        let lens = self
            .camera
            .lens(self.focus(), self.stage.focus, gpu.aspect())
            .avoid(
                self.camera,
                self.focus(),
                self.stage.origin,
                self.room.space().solids(),
            );
        let moving = actors::actors(&self.room, &self.stage, &self.play, self.mode);
        let style = hud::Caption {
            view: self.camera.view,
            mode: self.mode,
            route: self.route,
            paused: self.paused,
            help: self.hud == 1,
            recording: self.recording.as_ref().map(record::Tape::full),
        };
        let overlay = if self.hud == 2 {
            hud::Hud::default()
        } else {
            hud::draw(&self.stage, &self.room, &self.play, lens, style)
        };
        gpu.present(&Frame {
            lens,
            focus: self.stage.focus,
            seconds: self.play.state().tick as f32 / 60.,
            mode: self.mode,
            moving: &moving,
            overlay: &overlay.0,
        })
    }
}

struct App {
    game: Game,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    last: Instant,
    smoke: bool,
    frames: u32,
    active: bool,
    error: Option<anyhow::Error>,
}

impl App {
    fn handle(&mut self, event: &ActiveEventLoop, action: WindowEvent) -> Result<()> {
        let g = &mut self.game;
        match action {
            WindowEvent::CloseRequested => event.exit(),
            WindowEvent::Resized(s) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(s.width, s.height);
                }
            }
            WindowEvent::Focused(active) if !self.smoke => {
                g.controls = Controls::empty();
                self.active = active;
                self.last = Instant::now();
                if active && let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event: k, .. } => {
                if let PhysicalKey::Code(code) = k.physical_key {
                    if k.state == ElementState::Released {
                        g.controls.keys.remove(&code);
                    } else if code == Key::Escape {
                        event.exit();
                    } else if !k.repeat && g.controls.keys.insert(code) {
                        g.button(code)?;
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => g.controls.drag = state.is_pressed(),
            WindowEvent::CursorMoved { position, .. } => {
                if let Some((x, y)) = g.controls.cursor.replace((position.x, position.y))
                    && g.controls.drag
                    && g.camera.view != View::Fixed
                {
                    g.camera.orbit(
                        (x - position.x) as f32 * 0.006,
                        (position.y - y) as f32 * 0.004,
                    );
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let zoom = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.,
                };
                g.camera.radius = (g.camera.radius - zoom * 0.55).clamp(2.8, 17.);
            }
            WindowEvent::RedrawRequested if self.active && (!self.smoke || self.frames < 9) => {
                let now = Instant::now();
                let elapsed = now.saturating_duration_since(self.last);
                self.last = now;
                if self.smoke {
                    match self.frames {
                        0 => g.button(Key::KeyP)?,
                        2 | 5 => g.button(Key::KeyC)?,
                        3 => g.button(Key::F2)?,
                        6 => g.button(Key::F3)?,
                        _ => {}
                    }
                }
                g.update(if self.smoke {
                    Duration::from_millis(100)
                } else {
                    elapsed
                })?;
                if let Some(gpu) = &self.gpu
                    && g.present(gpu)?
                {
                    self.frames += 1;
                } else if self.smoke {
                    bail!("Unable to present smoke frame {}", self.frames);
                }
                if self.smoke && self.frames >= 9 {
                    event.exit();
                } else if !self.smoke
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let setup = || -> Result<_> {
            let window = Arc::new(
                event.create_window(
                    Window::default_attributes()
                        .with_title("Taktvale  /  Lantern Tor")
                        .with_visible(!self.smoke)
                        .with_inner_size(LogicalSize::new(1280., 720.))
                        .with_min_inner_size(LogicalSize::new(640., 360.)),
                )?,
            );
            let gpu =
                pollster::block_on(Gpu::new(Some(window.clone()), &self.game.stage.geometry))?;
            Ok((window, gpu))
        };
        match setup() {
            Ok((window, gpu)) => {
                self.gpu = Some(gpu);
                self.last = Instant::now();
                if self.smoke {
                    event.set_control_flow(winit::event_loop::ControlFlow::Poll);
                } else {
                    window.request_redraw();
                }
                self.window = Some(window);
            }
            Err(e) => {
                self.error = Some(e);
                event.exit();
            }
        }
    }
    fn about_to_wait(&mut self, event: &ActiveEventLoop) {
        // A hidden window may never receive a native redraw request on Windows.
        if self.smoke
            && self.gpu.is_some()
            && !event.exiting()
            && let Err(e) = self.handle(event, WindowEvent::RedrawRequested)
        {
            self.error = Some(e);
            event.exit();
        }
    }
    fn window_event(&mut self, event: &ActiveEventLoop, _id: WindowId, action: WindowEvent) {
        if let Err(e) = self.handle(event, action) {
            self.error = Some(e);
            event.exit();
        }
    }
}

fn play(room: Room, smoke: bool, record: Option<&Path>) -> Result<()> {
    if let Some(path) = record {
        ensure!(!path.try_exists()?, "Provide a new file to record a route");
    }
    let mut app = App {
        game: Game::new(room),
        window: None,
        gpu: None,
        last: Instant::now(),
        frames: 0,
        active: true,
        smoke,
        error: None,
    };
    if record.is_some() {
        app.game.recording = Some(record::Tape::default());
        app.game.paused = true;
    }
    let event_loop = EventLoop::new()?;
    event_loop.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e);
    }
    if let (Some(path), Some(tape)) = (record, app.game.recording.as_ref()) {
        tape.save(&app.game.room, app.game.play.state(), path)?;
    }
    if smoke {
        ensure!(
            app.frames >= 9 && app.game.play.state().tick == 54,
            "Smoke test interrupted"
        );
        println!(
            "{}",
            serde_json::json!({"presented":app.frames,"ticks":app.game.play.state().tick})
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [] => play(room(&[])?, false, None),
        [op, rest @ ..] if op == "play" => play(room(rest)?, false, None),
        [op, path, rest @ ..] if op == "record" => play(room(rest)?, false, Some(Path::new(path))),
        [op] if op == "smoke" => play(room(&[])?, true, None),
        [op, tick, dir, rest @ ..] if op == "capture" => capture::capture(
            &room(rest)?,
            tick.parse().context("Numeric tick required")?,
            Path::new(dir),
        ),
        [op, a, b] if op == "compare" => capture::compare(Path::new(a), Path::new(b), false),
        [op, flag, a, b] if op == "compare" && flag == "--portable" => {
            capture::compare(Path::new(a), Path::new(b), true)
        }
        _ => bail!(
            "Expected play [SCENE], record NEW_FILE [SCENE], capture TICK NEW_DIR [SCENE], compare [--portable] DIR DIR or smoke"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_cadence_and_views_do_not_change_scripted_play() {
        let mut g = Game::new(room(&[]).unwrap());
        let end = Play::sample(&g.room, 305).unwrap().record();
        for hz in [30_u64, 60, 144] {
            g.button(Key::KeyP).unwrap();
            for i in 1..=hz * 6 {
                if i % 49 == 0 {
                    g.button(Key::KeyC).unwrap();
                }
                let dt = i * 1_000_000_000 / hz - (i - 1) * 1_000_000_000 / hz;
                g.update(Duration::from_nanos(dt)).unwrap();
            }
            assert_eq!(g.play.record(), end);
            assert!(g.paused && g.room.complete(g.play.state()));
        }
    }
}
