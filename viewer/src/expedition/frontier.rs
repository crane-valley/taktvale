//! One game client for interactive expeditions, recorded input and offscreen evidence.
mod bench;
mod coop;
pub(crate) mod field;
mod panel;
mod report;
pub(crate) use report::retake;
#[cfg(test)]
mod tests;
mod window;
use crate::{
    Controls, Key,
    battle::models::{self, Encounter},
    gpu::{Frame, Gpu, Mode},
    hud::Hud,
    lighting,
    math::*,
    mesh::*,
    shell::{self, Screen},
    wilds::{
        fauna,
        land::{self, Chart, Trail},
    },
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::json;
use std::{
    cell::RefCell,
    fs::File,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use taktvale_action::{
    frontier::{
        self, Button, Commands, Effect, Game, Input, Journal, Kind, Mission, PropKind, Save, Stage,
    },
    wilds::feed::View as Snapshot,
};

fn bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= limit,
        "Expedition file exceeds the input cap"
    );
    Ok(bytes)
}
fn mission(args: &[String]) -> Result<Mission> {
    let data = match args {
        [] => frontier::SAMPLE.as_bytes().to_vec(),
        [f] => bounded(Path::new(f), frontier::MAX_BYTES)?,
        _ => bail!("Expected one optional mission file"),
    };
    Mission::read(&data).map_err(|s| anyhow!(s))
}
fn verified(path: &Path) -> Result<Journal> {
    let save = Save::read(&bounded(path, frontier::MAX_SAVE)?).map_err(|s| anyhow!(s))?;
    save.verify().map_err(|e| anyhow!(e))
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
#[derive(PartialEq, Clone, Copy)]
enum Pilot {
    Local,
    Guide,
    Demo,
    Replay,
}

struct Trip<'a> {
    sky: Mesh,
    chart: Chart<'a>,
    terrain: RefCell<Trail<'a>>,
    journal: Journal,
    battle: Encounter,
    record: Option<&'a Save>,
    slot: usize,
    pilot: Pilot,
    camera: Camera,
    mode: Mode,
    controls: Controls,
    button: Button,
    pressed: bool,
    locked: bool,
    hide: bool,
    paused: bool,
    march: bool,
    link: Option<coop::Link>,
    elapsed: u64,
    clock: u32,
    feedback: Option<(Effect, u32)>,
}
impl<'a> Trip<'a> {
    fn new(m: &'a Mission, slot: usize) -> Result<Self> {
        ensure!(slot < 4, "Use a traveler slot from 0 to 3");
        let journal = Journal::new(m.clone()).map_err(|e| anyhow!(e))?;
        let chart = Chart::expedition(frontier::units(m.spawn[slot]), &m.land);
        Ok(Self {
            sky: land::horizon(),
            chart,
            terrain: RefCell::new(Trail::new(chart, lighting::get().lean)),
            journal,
            battle: Encounter::default(),
            record: None,
            slot,
            pilot: Pilot::Demo,
            camera: Camera {
                azimuth: -1.56,
                pitch: 0.31,
                radius: 6.7,
                ..Camera::new(View::Orbit)
            },
            mode: Mode::Colour,
            controls: Controls::empty(),
            button: Button::Wait,
            pressed: false,
            locked: true,
            hide: false,
            paused: false,
            march: false,
            link: None,
            elapsed: 0,
            clock: 0,
            feedback: None,
        })
    }
    fn game(&self) -> &Game {
        self.journal.game()
    }
    fn at(&self) -> u32 {
        self.game().state().tick
    }
    fn fighting(&self) -> bool {
        self.game().state().stage == Stage::Encounter
    }
    fn den(&self) -> V {
        self.chart
            .cell(self.game().mission().land.landmark(Kind::Den))
    }
    fn center(&self) -> V {
        self.den() + metres(self.game().hunt().state().boss.at, [0; 3])
    }
    fn feet(&self, i: usize) -> V {
        let g = self.game();
        if self.fighting() {
            self.den() + metres(g.hunt().state().members[i].body.feet().world(), [0; 3])
        } else {
            self.chart.feet(g.state().team[i].at)
        }
    }
    fn done(&self) -> bool {
        self.game().finished() || self.record.is_some_and(|s| self.at() >= s.tick)
    }
    fn move_lens(&mut self) {
        let diff = self.feet(self.slot) - self.center();
        if diff.length() > 0.3 {
            self.camera.azimuth = diff.0.atan2(diff.2) + 0.39;
        }
    }
    fn advance(&mut self, cmd: Commands) -> Result<()> {
        let was = self.fighting();
        let before = *self.game().hunt().state();
        let (events, samples) = self.journal.inspect(cmd).map_err(|e| anyhow!(e))?;
        if was {
            self.battle
                .advance(&before, self.journal.game().hunt(), &samples);
        }
        if let Some(r) = events
            .actions
            .iter()
            .find(|r| usize::from(r.slot) == self.slot)
        {
            self.feedback = Some((r.effect, self.at()));
        }
        if !was && self.fighting() {
            self.locked = true;
            self.camera.pitch = 0.31;
            self.camera.radius = 7.2;
            self.feedback = None;
        } else if was && !self.fighting() {
            self.camera.azimuth = 1.12;
            self.camera.pitch = 0.26;
        }
        if self.fighting() && self.locked {
            self.move_lens();
        }
        Ok(())
    }
    fn seek(&mut self, t: u32) -> Result<()> {
        ensure!(
            t >= self.at() && t <= self.game().mission().ticks,
            "Invalid expedition boundary"
        );
        while self.at() < t {
            ensure!(
                !self.done(),
                "Expedition ends before the requested boundary"
            );
            let cmd = self.orders()?;
            self.advance(cmd)?;
        }
        Ok(())
    }
    fn above_ground(&self, target: V, eye: V, margin: f32) -> V {
        let mut lift = 0f32;
        for i in 1..=48 {
            let t = i as f32 / 48.;
            let p = target.blend(eye, t);
            let terrain = self.chart.ground(p.0, p.2).max(0.);
            lift = lift.max((terrain + margin * t + 0.09 - p.1) / t);
        }
        eye + Y * lift
    }
    fn camera_view(&self, aspect: f32) -> Lens {
        let feet = self.feet(self.slot);
        let target = if self.fighting() {
            feet.blend(
                self.center(),
                0.15f32.min(1.2 / (feet - self.center()).length().max(1.)),
            ) + Y * 0.61
        } else {
            feet
        };
        let mut lens = self.camera.lens(
            target,
            if self.fighting() { self.den() } else { target },
            aspect,
        );
        if self.camera.view != View::Orbit {
            return lens;
        }
        let pivot = target + Y * 1.15;
        let open = self.above_ground(pivot, lens.eye, 0.65);
        lens.forward = (pivot - open).unit();
        lens.right = lens.forward.cross(Y).unit();
        lens.up = lens.right.cross(lens.forward);
        let mut allowed = (open - pivot).length().min(self.camera.radius * 1.4);
        for prop in &self.game().mission().land.props {
            let at = self.chart.cell(prop.at);
            let h = match prop.kind {
                PropKind::Boulder => 1.99,
                PropKind::Lantern => 3.8,
                _ => 9.,
            };
            let r = prop.radius_cm() as f32 * 0.01;
            let side = (X + Z) * r;
            if let Some(d) = intercept(pivot, -lens.forward, at - side - Y, at + side + Y * h) {
                allowed = allowed.min(d - 0.27);
            }
        }
        lens.eye = pivot - lens.forward * allowed.max(0.38);
        lens
    }
    fn frame<T>(
        &self,
        lens: Lens,
        hud: bool,
        marks: bool,
        submit: impl FnOnce(&Frame<'_>) -> Result<T>,
    ) -> Result<T> {
        let g = self.game();
        let focus = if self.fighting() {
            self.den()
        } else {
            self.feet(self.slot)
        };
        let seconds = self.at() as f32 / 60.;
        let mut moving = if self.fighting() {
            let mut crowd = self.battle.compose(g.hunt(), self.slot, self.mode, marks);
            crowd.offset_actors(self.den());
            crowd
        } else {
            let mut m = Mesh::default();
            let view = Snapshot::sample(g.wildlife(), self.slot as u8).map_err(|e| anyhow!(e))?;
            fauna::populate(
                &mut m,
                self.chart,
                view.actors(),
                lens.eye,
                g.wildlife().tick() as f32 / 60.,
                self.slot as u64 + 1,
            );
            m
        };
        self.sites(&mut moving, focus, marks);
        self.terrain.borrow_mut().place(focus, &mut moving)?;
        let overlay = if hud { self.panel(lens).0 } else { Vec::new() };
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

pub fn run(args: &[String]) -> Result<()> {
    if args.first().is_some_and(|op| op == "host" || op == "join") {
        return coop::launch(args);
    }
    let (slot, args) = match args {
        [flag, n, tail @ ..] if flag == "--slot" => (n.parse()?, tail),
        rest => (0, rest),
    };
    ensure!(slot < 4, "Choose a zero-based slot from 0 to 3");
    match args {
        [op, rest @ ..] if op == "play" || op == "demo" => {
            window::launch(&mission(rest)?, slot, op, None, None)
        }
        [op, new, rest @ ..] if op == "record" || op == "smoke" || op == "march" => {
            window::launch(&mission(rest)?, slot, op, None, Some(Path::new(new)))
        }
        [op, file] if op == "replay" => {
            let saved = verified(Path::new(file))?.save();
            window::launch(&saved.mission, slot, op, Some(&saved), None)
        }
        [op, file, new] if op == "resume" => {
            let saved = verified(Path::new(file))?.save();
            window::launch(&saved.mission, slot, op, Some(&saved), Some(Path::new(new)))
        }
        [op, stride, rest @ ..] if op == "bench" => {
            bench::measure(&mission(rest)?, slot, stride.parse()?)
        }
        _ => report::run(args, slot),
    }
}
