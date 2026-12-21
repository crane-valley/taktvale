mod actors;
mod battle;
mod camp;
mod capture;
mod cover;
#[cfg(feature = "fir-creek")]
mod creek;
mod director;
mod field;
mod forest;
#[cfg(feature = "fir-creek")]
#[path = "../forest_pack.rs"]
pub mod forest_pack;
mod frontier;
mod gpu;
mod grove;
mod hud;
mod landscape;
mod light_room;
mod lighting;
mod look;
mod lotus;
mod math;
mod meadow;
mod mesh;
mod particles;
#[path = "../parts.rs"]
mod parts;
mod play;
mod post;
mod post_lab;
mod record;
mod reflection_lab;
mod rig;
mod route_bench;
mod sanctum;
mod shell;
mod shrine;
mod stream;
mod studio;
mod study;
mod sun_lab;
#[path = "../vector.rs"]
mod vector;
mod water_lab;
mod wilds;
mod wind;
mod world;

use anyhow::{Context, Result, bail, ensure};
use gpu::{Frame, Gpu, Mode};
use math::{Camera, View, Y, metres};
use play::Play;
use std::{collections::BTreeSet, fs::File, io::Read, path::Path, time::Duration};
use taktvale_action::{
    room3::{MAX_BYTES, Room, SAMPLE},
    space3::Input,
};
use winit::keyboard::KeyCode as Key;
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
    props: Vec<studio::Prop>,
    start_light: Option<u8>,
}

impl Game {
    fn new(room: Room) -> Result<Self> {
        let stage = Stage::build(&room)?;
        let play = Play::new(&room);
        Ok(Self {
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
            props: Vec::new(),
            start_light: None,
        })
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
        self.render(gpu.aspect(), |frame| gpu.present(frame))
    }

    fn render<T>(&self, aspect: f32, submit: impl FnOnce(&Frame<'_>) -> Result<T>) -> Result<T> {
        let lens = self
            .camera
            .lens(self.focus(), self.stage.focus, aspect)
            .avoid(
                self.camera,
                self.focus(),
                self.stage.origin,
                self.room.space().solids(),
            );
        let mut moving = actors::actors(&self.room, &self.stage, &self.play, self.mode);
        studio::decorate(&self.props, &mut moving);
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
        submit(&Frame {
            lens,
            focus: self.stage.focus,
            seconds: self.play.state().tick as f32 / 60.,
            mode: self.mode,
            moving: &moving,
            overlay: &overlay.0,
        })
    }
}

impl shell::Screen for Game {
    fn title(&self) -> &'static str {
        if self.stage.geometry.pond.is_some() {
            "Taktvale  /  Lotus Crossing"
        } else {
            "Taktvale  /  Lantern Tor"
        }
    }
    fn start_light(&self) -> Option<u8> {
        self.start_light
    }
    fn controls(&mut self) -> &mut Controls {
        &mut self.controls
    }
    fn camera(&mut self) -> &mut Camera {
        &mut self.camera
    }
    fn geometry(&self) -> &mesh::Mesh {
        &self.stage.geometry
    }
    fn button(&mut self, key: Key) -> Result<()> {
        self.button(key)
    }
    fn update(&mut self, dt: Duration) -> Result<()> {
        self.update(dt)
    }
    fn present(&self, gpu: &Gpu) -> Result<bool> {
        self.present(gpu)
    }
    fn tick(&self) -> u32 {
        self.play.state().tick
    }
}

fn play(room: Room, smoke: bool, record: Option<&Path>) -> Result<()> {
    let mut game = Game::new(room)?;
    if let Some(path) = record {
        ensure!(!path.try_exists()?, "Provide a new file to record a route");
        game.recording = Some(record::Tape::default());
        game.paused = true;
    }
    let game = shell::run(game, smoke)?;
    if let (Some(path), Some(tape)) = (record, game.recording.as_ref()) {
        tape.save(&game.room, game.play.state(), path)?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match lighting::configure(stream::configure(&args)?)? {
        #[cfg(feature = "fir-creek")]
        [op, rest @ ..] if op == "creek" => creek::run(rest),
        #[cfg(not(feature = "fir-creek"))]
        [op, ..] if op == "creek" => bail!("Build taktvale-3d with --features fir-creek"),
        [op, rest @ ..] if op == "look" => look::run(rest),
        [op, rest @ ..] if op == "trees" => forest::trees::run(rest),
        [op, rest @ ..] if op == "cover" => cover::run(rest),
        [op, rest @ ..] if op == "effects" => particles::run(rest),
        [op, rest @ ..] if op == "wind" => wind::run(rest),
        [op, rest @ ..] if op == "studio" => studio::run(rest),
        [op, rest @ ..] if op == "mesh" => stream::run(rest),
        [op, model, path] if op == "study" => study::run(model, Path::new(path)),
        [op, path] if op == "water-lab" => water_lab::run(Path::new(path)),
        [op, path] if op == "post-lab" => post_lab::run(Path::new(path)),
        [op, path] if op == "reflection-lab" => reflection_lab::run(Path::new(path)),
        [op, path] if op == "grid-lab" => light_room::grids(Path::new(path)),
        [op, path] if op == "relay-lab" => light_room::relay(Path::new(path)),
        [op, path] if op == "sun-lab" => sun_lab::run(Path::new(path)),
        [op, path] if op == "lighting-lab" => light_room::run(Path::new(path)),
        [op, target] if op == "shots" => director::example(target),
        [op, tick, plan, dir, rest @ ..] if op == "shots" => capture::save(
            &room(rest)?,
            tick.parse()?,
            Path::new(dir),
            Some(director::Plan::read(Path::new(plan))?),
        ),
        [op, rest @ ..] if op == "frontier" => frontier::run(rest),
        [op, rest @ ..] if op == "wilds" => wilds::run(rest),
        [op, rest @ ..] if op == "camp" => camp::run(rest),
        [op, rest @ ..] if op == "hunt" => battle::run(rest),
        [op, rest @ ..] if op == "route-bench" => route_bench::run(room(rest)?),
        [] => play(room(&[])?, false, None),
        [op, rest @ ..] if op == "play" => play(room(rest)?, false, None),
        [op, path, rest @ ..] if op == "record" => play(room(rest)?, false, Some(Path::new(path))),
        [op, rest @ ..] if op == "smoke" => play(room(rest)?, true, None),
        [op, tick, dir, rest @ ..] if op == "capture" => capture::save(
            &room(rest)?,
            tick.parse().context("Numeric tick required")?,
            Path::new(dir),
            None,
        ),
        [op, a, b] if op == "compare" => capture::compare(Path::new(a), Path::new(b), false),
        [op, flag, a, b] if op == "compare" && flag == "--portable" => {
            capture::compare(Path::new(a), Path::new(b), true)
        }
        _ => bail!(
            "Expected look, trees, cover, effects, wind, studio, mesh, frontier, wilds, shots, study, lighting-lab, reflection-lab, water-lab, grid-lab, relay-lab, sun-lab, post-lab, camp, hunt, route-bench [SCENE], play [SCENE], record NEW_FILE [SCENE], capture TICK NEW_DIR [SCENE], compare [--portable] DIR DIR or smoke [SCENE]"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_cadence_and_views_do_not_change_scripted_play() {
        let mut g = Game::new(room(&[]).unwrap()).unwrap();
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
