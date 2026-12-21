//! A playable observation trail. Gameplay uses the same integer inputs as the CLI.
mod album;
pub(crate) use album::retake;
pub(crate) mod fauna;
pub(crate) mod land;
#[cfg(test)]
mod tests;
use crate::{
    Controls, Key,
    gpu::{Frame, Gpu, Mode},
    hud::Hud,
    math::*,
    mesh::Mesh,
    shell::{self, Screen},
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use land::{Chart, Trail};
use serde_json::json;
use std::{
    cell::RefCell,
    fs::File,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use taktvale_action::wilds::{
    self, Coord, Hike, Kind, Plan, World,
    feed::{Actor, View as Snapshot},
};

fn plan(args: &[String]) -> Result<Plan> {
    match args {
        [] => Plan::read(wilds::SAMPLE.as_bytes()).map_err(|s| anyhow!(s)),
        [file] => {
            let mut data = vec![];
            File::open(file)?
                .take(wilds::MAX_INPUT as u64 + 1)
                .read_to_end(&mut data)?;
            Plan::read(&data).map_err(|s| anyhow!(s))
        }
        _ => bail!("Expected at most one world file"),
    }
}
enum Journey {
    Replay(World, u8),
    Free(Hike),
}
impl Journey {
    fn at(&self) -> Coord {
        match self {
            Self::Replay(w, slot) => w.position(*slot).unwrap(),
            Self::Free(g) => g.position(),
        }
    }
    fn tick(&self) -> u32 {
        match self {
            Self::Replay(w, _) => w.tick(),
            Self::Free(g) => g.tick(),
        }
    }
    fn actors(&self) -> Vec<Actor> {
        match self {
            Self::Replay(w, slot) => Snapshot::sample(w, *slot)
                .expect("checked slot")
                .into_actors(),
            Self::Free(g) => g.actors(),
        }
    }
    fn observer(&self) -> u64 {
        match self {
            Self::Free(_) => 1,
            Self::Replay(_, slot) => u64::from(*slot) + 1,
        }
    }
}
struct Walk {
    sky: Mesh,
    terrain: RefCell<Trail<'static>>,
    chart: Chart<'static>,
    game: Journey,
    frames: u32,
    limit: u32,
    budget: u64,
    mode: Mode,
    camera: Camera,
    paused: bool,
    finished: bool,
    hide: bool,
    controls: Controls,
    track: Option<u64>,
    smoke: bool,
}

impl Walk {
    fn new(p: Plan, slot: u8, free: bool) -> Result<Self> {
        let start = p
            .paths
            .iter()
            .find(|p| p.slot == slot)
            .context("Unknown traveler")?
            .start;
        let chart = Chart::new(start, p.seed);
        let (game, limit) = if free {
            let h = Hike::new(&p, slot).map_err(|e| anyhow!(e))?;
            let limit = h.duration();
            (Journey::Free(h), limit)
        } else {
            let limit = p.ticks;
            (
                Journey::Replay(World::new(p).map_err(|e| anyhow!(e))?, slot),
                limit,
            )
        };
        Ok(Self {
            sky: land::horizon(),
            terrain: RefCell::new(Trail::new(chart, crate::lighting::get().lean)),
            chart,
            game,
            frames: 0,
            limit,
            budget: 0,
            mode: Mode::Colour,
            camera: Camera {
                azimuth: -1.12,
                pitch: 0.194,
                radius: 5.5,
                ..Camera::new(View::Orbit)
            },
            paused: false,
            finished: false,
            hide: false,
            controls: Controls::empty(),
            track: None,
            smoke: false,
        })
    }
    fn advance(&mut self, t: u32) -> Result<()> {
        let Journey::Replay(w, _) = &mut self.game else {
            bail!("Only recorded paths support seeking")
        };
        w.advance_to(t).map_err(|e| anyhow!(e))
    }
    fn focus(&self) -> V {
        self.chart.feet(self.game.at())
    }
    fn next(&mut self) -> Result<()> {
        match &mut self.game {
            Journey::Replay(w, _) => w.advance().map_err(|e| anyhow!(e))?,
            Journey::Free(h) => {
                let input = self.controls.input(self.camera);
                let speed = if self.controls.keys.contains(&Key::ShiftLeft) {
                    512
                } else {
                    288
                };
                let amount = if input.x != 0 && input.z != 0 {
                    (i32::from(speed) * 181 / 256) as i16
                } else {
                    speed
                };
                let step = if self.smoke {
                    [512, 0]
                } else {
                    [i16::from(input.x) * amount, i16::from(input.z) * amount]
                };
                match h.step(step) {
                    Err("leg_limit") => self.finished = true,
                    result => result.map_err(|e| anyhow!(e))?,
                }
            }
        }
        self.finished |= self.game.tick() == self.limit;
        if self.finished {
            self.paused = true;
        }
        Ok(())
    }
    fn lens(&self, aspect: f32, actors: &[Actor]) -> Lens {
        let mut target = self.focus();
        let mut camera = self.camera;
        if let Some(id) = self.track
            && let Some(actor) = actors
                .iter()
                .find(|a| a.body.id == id && (self.chart.feet(a.at) - self.focus()).length() < 31.)
        {
            target = self.chart.feet(actor.at) + Y * (height(actor.body.kind) - 1.15);
            camera.radius = match actor.body.kind {
                Kind::Hare => 2.,
                Kind::Boar => 3.6,
                _ => 5.,
            };
        }
        let mut lens = camera.lens(target, target, aspect);
        if camera.view == View::Orbit {
            let pivot = target + Y * 1.15;
            for i in 1..=28 {
                let q = pivot.blend(lens.eye, i as f32 / 28.);
                if q.1 < self.chart.ground(q.0, q.2).max(0.) + 0.11 {
                    lens.eye = pivot.blend(lens.eye, (i - 1).max(1) as f32 / 28.);
                    break;
                }
            }
        }
        lens
    }
    fn panel(&self, actors: &[Actor]) -> Vec<u8> {
        let mut ui = Hud::default();
        let [x, z] = wilds::region(self.game.at());
        let status = if self.finished {
            "END OF TRAIL"
        } else if self.paused {
            "PAUSED"
        } else if matches!(self.game, Journey::Free(_)) {
            "EXPLORE"
        } else {
            "REPLAY"
        };
        ui.veil([0., 0., 414., 118.], 0.73, 0.);
        ui.sigil(48., 49., 18., 0xf2bc65);
        ui.text(85., 26., 2.76, "RIDGEWATER", 0xfff1cc);
        ui.text(85., 57., 1.84, &format!("{status}    {x} / {z}"), 0xafe3d6);
        ui.veil([0., 649., 1280., 78.], 0.57, 0.69);
        let focus = self.focus();
        let n = actors
            .iter()
            .filter(|a| {
                a.body.kind != Kind::Traveller && (self.chart.feet(a.at) - focus).length() < 20.
            })
            .count();
        ui.text(
            32.,
            678.,
            1.93,
            &format!("T {}   NEARBY {n}", self.game.tick()),
            0xffe5a1,
        );
        let move_or_step = if matches!(self.game, Journey::Free(_)) {
            ("WASD", "MOVE")
        } else {
            (".", "STEP")
        };
        ui.prompt(
            1247.,
            675.,
            &[
                move_or_step,
                ("F", "TRACK"),
                ("C", "VIEW"),
                ("P", "PAUSE"),
                ("F1", "HIDE"),
            ],
        );
        ui.0
    }
    fn frame<R>(
        &self,
        lens: Lens,
        actors: &[Actor],
        hud: bool,
        submit: impl FnOnce(&Frame<'_>) -> Result<R>,
    ) -> Result<R> {
        let focus = self.focus();
        let seconds = self.game.tick() as f32 / 60.;
        let mut moving = Mesh::default();
        self.terrain.borrow_mut().place(focus, &mut moving)?;
        fauna::populate(
            &mut moving,
            self.chart,
            actors,
            lens.eye,
            seconds,
            self.game.observer(),
        );
        let overlay = if hud && !self.hide && !crate::lighting::get().clean {
            self.panel(actors)
        } else {
            vec![]
        };
        submit(&Frame {
            focus,
            lens,
            moving: &moving,
            mode: self.mode,
            seconds,
            overlay: &overlay,
        })
    }
}

fn height(kind: Kind) -> f32 {
    match kind {
        Kind::Hart => 1.17,
        Kind::Hare => 0.32,
        Kind::Boar => 0.62,
        Kind::Traveller => 1.13,
    }
}
impl Screen for Walk {
    fn title(&self) -> &'static str {
        "Taktvale  |  Ridgewater"
    }
    fn controls(&mut self) -> &mut Controls {
        &mut self.controls
    }
    fn camera(&mut self) -> &mut Camera {
        &mut self.camera
    }
    fn geometry(&self) -> &Mesh {
        &self.sky
    }
    fn tick(&self) -> u32 {
        self.frames
    }
    fn button(&mut self, key: Key) -> Result<()> {
        match key {
            Key::KeyP if !self.finished => self.paused = !self.paused,
            Key::Period if self.paused && !self.finished => self.next()?,
            Key::F1 => self.hide = !self.hide,
            Key::F2 | Key::F3 => {
                let mode = if key == Key::F2 {
                    Mode::Depth
                } else {
                    Mode::Contact
                };
                self.mode = if self.mode == mode {
                    Mode::Colour
                } else {
                    mode
                };
            }
            Key::KeyC => {
                self.camera.view = if self.camera.view == View::Orbit {
                    View::Fixed
                } else {
                    View::Orbit
                }
            }
            Key::KeyF => {
                self.track = if self.track.is_some() {
                    None
                } else {
                    self.game
                        .actors()
                        .iter()
                        .filter(|a| a.body.kind != Kind::Traveller)
                        .map(|a| ((self.chart.feet(a.at) - self.focus()).length(), a.body.id))
                        .filter(|a| a.0 <= 24.)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|p| p.1)
                };
            }
            _ => {}
        }
        Ok(())
    }
    fn update(&mut self, dt: Duration) -> Result<()> {
        self.budget += dt.as_nanos().min(250_000_000) as u64 * 60;
        while self.budget >= 1_000_000_000 {
            self.budget -= 1_000_000_000;
            self.frames = self.frames.saturating_add(1);
            if !self.paused {
                self.next()?;
            }
        }
        Ok(())
    }
    fn present(&self, gpu: &Gpu) -> Result<bool> {
        let actors = self.game.actors();
        self.frame(self.lens(gpu.aspect(), &actors), &actors, true, |frame| {
            gpu.present(frame)
        })
    }
}

fn launch(p: Plan, slot: u8, live: bool, smoke: bool, path: Option<&Path>) -> Result<()> {
    if !live {
        p.budget(p.ticks).map_err(|e| anyhow!(e))?;
    }
    if let Some(file) = path {
        ensure!(!file.try_exists()?, "Choose a new route file");
    }
    let mut g = Walk::new(p, slot, live)?;
    g.smoke = smoke;
    g.paused = smoke;
    let g = shell::run(g, smoke)?;
    if let Some(path) = path {
        let Journey::Free(walk) = g.game else {
            bail!("Expected live inputs")
        };
        let (plan, w) = walk.finish().map_err(|e| anyhow!(e))?;
        let data = serde_json::to_vec(plan)?;
        let mut file = File::create_new(path)?;
        file.write_all(&data)?;
        file.sync_all()?;
        println!(
            "{}",
            json!({"tick":w.tick(),"state":w.digest(),"counts":w.counts(),"route_bytes":data.len()})
        );
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let (slot, args) = match args {
        [op, n, rest @ ..] if op == "--slot" => (n.parse()?, rest),
        rest => (0, rest),
    };
    match args {
        [op, rest @ ..] if op == "play" || op == "demo" => {
            launch(plan(rest)?, slot, op == "play", false, None)
        }
        [op, path, rest @ ..] if op == "smoke" || op == "record" => launch(
            plan(rest)?,
            slot,
            true,
            op == "smoke",
            Some(Path::new(path)),
        ),
        _ => album::run(args, slot),
    }
}
