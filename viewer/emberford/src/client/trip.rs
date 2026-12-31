mod link;
mod panel;
mod settings;
mod still;
#[cfg(test)]
mod tests;

use crate::client::{
    Key,
    chart::{Chart, Trail},
    desk::Desk,
    embers, fauna,
    fight::{Encounter, units},
    gpu::{Frame, Land, Mode},
    look::Look,
    math::*,
    menu::{Cue, Menu},
    mesh::Mesh,
    play::{self, Game as _},
    sites,
};
use anyhow::{Result, anyhow, bail, ensure};
use link::Link;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use taktvale_expedition::frontier::{
    self, Button, Commands, Effect, Game, Input, Journal, Kind, Mission, Recording, Save, Stage,
};
use taktvale_expedition::hunt::{self, Check, Decision};
use taktvale_expedition::wilds::feed::View as Herd;

const USAGE: &str = "Use [OPTIONS] play | demo | smoke | record NEW | resume SAVE NEW | replay SAVE \
| host PORT SEATS | join PORT SLOT | capture TICK NEW_DIR";
const SECOND: u64 = 1_000_000_000;

fn told(code: &str) -> anyhow::Error {
    anyhow!(code.to_owned())
}

fn bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    let file = File::open(path)?;
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "The expedition file is too large");
    Ok(bytes)
}

fn mission(args: &[String]) -> Result<Mission> {
    let data = match args {
        [] => frontier::SAMPLE.as_bytes().to_vec(),
        [file] => bounded(Path::new(file), frontier::MAX_BYTES)?,
        _ => bail!("Name at most one mission file"),
    };
    Mission::read(&data).map_err(told)
}

fn saved(path: &str) -> Result<Save> {
    let save = Save::read(&bounded(Path::new(path), frontier::MAX_SAVE)?).map_err(told)?;
    Ok(save.verify().map_err(told)?.save())
}

#[derive(PartialEq, Clone, Copy)]
enum Pilot {
    Local,
    Guide,
    Demo,
    Replay,
}

struct Trip {
    desk: Desk,
    chart: Chart,
    trail: Trail,
    journal: Journal,
    battle: Encounter,
    record: Option<Save>,
    slot: usize,
    pilot: Pilot,
    button: Button,
    lock: Option<f32>,
    link: Option<Link>,
    budget: u64,
    feedback: Option<(Effect, u32)>,
}

impl Trip {
    fn new(m: &Mission, slot: usize, look: Look) -> Result<Self> {
        ensure!(slot < 4, "Choose a slot from 0 to 3");
        let camera = Camera {
            azimuth: -1.56,
            pitch: 0.31,
            radius: 6.7,
            ..Camera::new(View::Orbit)
        };
        let mut trip = Self {
            desk: Desk::new(Menu::silent(settings::BINDINGS), camera, look),
            chart: Chart::new(frontier::units(m.spawn[slot]), m.land.clone()),
            trail: Trail::new(look.lean),
            journal: Journal::new(m.clone()).map_err(told)?,
            battle: Encounter::default(),
            record: None,
            slot,
            pilot: Pilot::Demo,
            button: Button::Wait,
            lock: None,
            link: None,
            budget: 0,
            feedback: None,
        };
        trip.settle();
        Ok(trip)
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
        let den = self.game().mission().land.landmark(Kind::Den);
        self.chart.cell(den)
    }

    fn guardian(&self) -> V {
        self.den() + units(self.game().hunt().state().boss.at)
    }

    fn feet(&self, slot: usize) -> V {
        let g = self.game();
        if self.fighting() {
            self.den() + units(g.hunt().state().members[slot].body.feet().world())
        } else {
            self.chart.feet(g.state().team[slot].at)
        }
    }

    fn done(&self) -> bool {
        self.game().finished() || self.record.as_ref().is_some_and(|s| self.at() >= s.tick)
    }

    fn settle(&mut self) {
        let focus = self.feet(self.slot);
        self.trail.follow(&self.chart, focus)
    }

    fn face(&mut self) {
        let away = self.feet(self.slot) - self.guardian();
        if away.length() > 0.3 {
            self.desk.camera.azimuth = away.0.atan2(away.2) + 0.39
        }
        self.lock = Some(self.desk.camera.azimuth)
    }

    fn advance(&mut self, commands: Commands) -> Result<()> {
        let was = self.fighting();
        let before = *self.game().hunt().state();
        let (events, checks) = self.journal.inspect(commands).map_err(told)?;
        if was {
            let hunt = self.journal.game().hunt();
            self.battle.advance(&before, hunt, &checks);
            self.hear(&before, &checks)
        }
        let own = events
            .actions
            .iter()
            .find(|r| usize::from(r.slot) == self.slot)
            .filter(|r| self.pilot == Pilot::Local || r.effect != Effect::AlreadyDone);
        if let Some(r) = own {
            self.feedback = Some((r.effect, self.at()));
            self.desk.menu.cue(answer(r.effect))
        }
        match (was, self.fighting()) {
            (false, true) => {
                (self.desk.camera.pitch, self.desk.camera.radius) = (0.31, 7.2);
                self.feedback = None;
                self.face()
            }
            (true, false) => {
                (self.desk.camera.azimuth, self.desk.camera.pitch) = (1.12, 0.26);
                self.lock = None
            }
            (_, true) if self.lock == Some(self.desk.camera.azimuth) => self.face(),
            _ => self.lock = None,
        }
        Ok(())
    }

    fn hear(&mut self, before: &hunt::State, checks: &[Check]) {
        let hits = checks.iter().filter(|c| c.result == Decision::Hit);
        let own =
            |c: &Check| [c.candidate.attacker, c.candidate.target].contains(&(self.slot as u8));
        let struck = hits.into_iter().any(own);
        let boss = self.game().hunt().state().boss;
        let cast = boss.cast.map(|c| c.start) != before.boss.cast.map(|c| c.start);
        if boss.hp == 0 && before.boss.hp > 0 {
            self.desk.menu.cue(Cue::Finish)
        } else if struck {
            self.desk.menu.cue(Cue::Impact)
        } else if cast && boss.cast.is_some() {
            self.desk.menu.cue(Cue::Warn)
        }
    }

    fn held(&self) -> Input {
        let [x, z] = self.desk.controls.steps(self.desk.camera);
        let held = |key| self.fighting() && self.desk.controls.keys.has(key);
        let button = if held(Key::K) {
            Button::Heavy
        } else if held(Key::J) {
            Button::Light
        } else {
            Button::Wait
        };
        Input { x, z, button }
    }

    fn orders(&mut self) -> Result<Commands> {
        if let Some(save) = &self.record {
            return save.at(self.at()).map_err(told);
        }
        let mut commands = self.game().scripted();
        if self.pilot == Pilot::Local {
            let mut input = self.held();
            let tapped = std::mem::take(&mut self.button);
            if tapped != Button::Wait {
                input.button = tapped
            }
            commands[self.slot] = input
        }
        Ok(commands)
    }

    fn next(&mut self) -> Result<()> {
        if !self.done() {
            let orders = self.orders()?;
            self.advance(orders)?
        }
        self.desk.paused |= self.done();
        Ok(())
    }

    fn seek(&mut self, tick: u32) -> Result<()> {
        let ahead = (self.at()..=self.game().mission().ticks).contains(&tick);
        ensure!(ahead, "The expedition has no such tick ahead");
        while self.at() < tick {
            ensure!(!self.done(), "The expedition ends before that tick");
            let orders = self.orders()?;
            self.advance(orders)?
        }
        self.settle();
        Ok(())
    }

    fn above_ground(&self, target: V, eye: V) -> V {
        let mut lift = 0f32;
        for i in 1..=48 {
            let t = i as f32 / 48.;
            let p = target.blend(eye, t);
            let ground = self.chart.ground(p.0, p.2).max(0.);
            lift = lift.max((ground + 0.65 * t + 0.09 - p.1) / t)
        }
        eye + Y * lift
    }

    fn lens(&self, aspect: f32) -> Lens {
        let feet = self.feet(self.slot);
        let (target, centre) = if self.fighting() {
            let boss = self.guardian();
            let lean = 0.15f32.min(1.2 / (feet - boss).length().max(1.));
            (feet.blend(boss, lean) + Y * 0.61, self.den())
        } else {
            (feet, feet)
        };
        let mut lens = self.desk.camera.lens(target, centre, aspect);
        if self.desk.camera.view == View::Orbit {
            let pivot = target + Y * 1.15;
            lens.eye = self.above_ground(pivot, lens.eye);
            lens.forward = (pivot - lens.eye).unit();
            lens.right = lens.forward.cross(Y).unit();
            lens.up = lens.right.cross(lens.forward)
        }
        lens
    }

    fn compose(&self, lens: Lens, mode: Mode, markers: bool) -> Result<Mesh> {
        let g = self.game();
        let mut m = if self.fighting() {
            let mut m = self.battle.compose(g.hunt(), self.slot, mode, markers);
            m.offset_actors(self.den());
            m
        } else {
            let mut m = Mesh::default();
            let herd = Herd::sample(g.wildlife(), self.slot as u8).map_err(told)?;
            let seconds = g.wildlife().tick() as f32 / 60.;
            fauna::populate(&mut m, &self.chart, herd.actors(), lens.eye, seconds);
            m
        };
        let focus = self.feet(self.slot);
        sites::draw(&mut m, &self.chart, g, self.slot, focus, markers);
        embers::draw(&mut m);
        Ok(m)
    }

    fn frame<R>(
        &self,
        lens: Lens,
        mode: Mode,
        size: [u32; 2],
        draw: impl FnOnce(&Frame) -> R,
    ) -> Result<R> {
        let desk = &self.desk;
        let shown = !desk.hide && !desk.look.clean;
        let moving = self.compose(lens, mode, shown)?;
        let menu = desk.menu.visible().then_some(&desk.menu);
        let overlay = if shown && menu.is_none() && mode != Mode::Depth {
            panel::draw(self, lens, size).0
        } else {
            vec![]
        };
        let orbit = desk.camera.view == View::Orbit;
        Ok(draw(&Frame {
            look: desk.look,
            lens,
            focus: self.feet(self.slot),
            cutaway: if orbit { 1.6 } else { 4. },
            seconds: self.at() as f32 / 60.,
            mode,
            pages: self.trail.pages(),
            moving: &moving,
            overlay: &overlay,
            menu,
        }))
    }

    fn store(&self, path: &Path) -> Result<()> {
        let journal = self.journal.save().verify().map_err(told)?;
        ensure!(
            journal.game().report() == self.game().report(),
            "The recording plays back differently"
        );
        let placement = self.link.as_ref().and_then(|link| link.placement);
        let recording = Recording::capture(journal, placement)?;
        let mut file = File::create_new(path)?;
        file.write_all(&serde_json::to_vec(&recording)?)?;
        file.sync_all()?;
        Ok(())
    }
}

fn answer(effect: Effect) -> Cue {
    match effect {
        Effect::Gathered | Effect::Ate => Cue::Gather,
        Effect::Forged | Effect::Built => Cue::Build,
        Effect::Delivered => Cue::Finish,
        Effect::Entered => Cue::Warn,
        _ => Cue::Select,
    }
}

impl play::Game for Trip {
    const TITLE: &'static str = "Taktvale  |  Emberford";

    fn land(lean: bool) -> Land {
        Chart::land(lean)
    }

    fn desk(&self) -> &Desk {
        &self.desk
    }

    fn desk_mut(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn tick(&self) -> u32 {
        self.at()
    }

    fn marker(&self) -> u64 {
        let link = self.link.as_ref().map_or(0, Link::marker);
        u64::from(self.at()) << 16 | u64::from(link)
    }

    fn connected(&self) -> bool {
        self.link.is_some()
    }

    fn blur(&mut self) {
        self.desk.blur();
        self.button = Button::Wait;
        if let Some(link) = &self.link {
            link.release(self.pilot == Pilot::Guide)
        }
    }

    fn picture<R>(&self, size: [u32; 2], draw: impl FnOnce(&Frame) -> R) -> Result<R> {
        let [w, h] = size.map(|v| v.max(1) as f32);
        self.frame(self.lens(w / h), self.desk.mode, size, draw)
    }

    fn primary(&mut self) {
        if self.pilot == Pilot::Local {
            self.button = if self.fighting() {
                Button::Light
            } else {
                Button::Use
            }
        }
    }

    fn button(&mut self, key: Key) -> Result<()> {
        if self.desk.button(key) {
            return Ok(());
        }
        match key {
            Key::P if self.link.is_none() && !self.done() => self.desk.paused = !self.desk.paused,
            Key::Period if self.desk.paused => {
                self.next()?;
                self.settle()
            }
            Key::G if matches!(self.pilot, Pilot::Local | Pilot::Guide) => {
                self.pilot = if self.pilot == Pilot::Local {
                    Pilot::Guide
                } else {
                    Pilot::Local
                };
                self.blur()
            }
            Key::L if self.fighting() => match self.lock.take() {
                Some(_) => {}
                None => self.face(),
            },
            Key::Digit1 | Key::Digit2 | Key::Digit3 | Key::Digit4
                if matches!(self.pilot, Pilot::Demo | Pilot::Replay) =>
            {
                self.slot = match key {
                    Key::Digit1 => 0,
                    Key::Digit2 => 1,
                    Key::Digit3 => 2,
                    _ => 3,
                };
                self.settle()
            }
            _ if self.pilot == Pilot::Local => {
                self.button = match (self.fighting(), key) {
                    (false, Key::E) => Button::Use,
                    (false, Key::Q) => Button::Eat,
                    (true, Key::J) => Button::Light,
                    (true, Key::K) => Button::Heavy,
                    (true, Key::ShiftLeft) => Button::Dodge,
                    (true, Key::Space) => Button::Jump,
                    _ => self.button,
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn update(&mut self, elapsed: Duration) -> Result<()> {
        if self.link.is_some() {
            self.receive()?
        } else if self.desk.paused {
            self.budget = 0
        } else {
            self.budget += elapsed.as_nanos().min(SECOND.into()) as u64 * 60;
            while self.budget >= SECOND && !self.desk.paused {
                self.budget -= SECOND;
                self.next()?
            }
        }
        self.settle();
        Ok(())
    }
}

fn vacant(path: &Path) -> Result<()> {
    ensure!(!path.try_exists()?, "Choose a new recording file");
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
    let there = folder.is_none_or(Path::is_dir);
    ensure!(there, "The folder of the recording does not exist");
    Ok(())
}

fn launch(trip: Trip, smoke: bool, out: Option<&Path>) -> Result<()> {
    out.map_or(Ok(()), vacant)?;
    open(trip, smoke, |trip| finish(&trip, out))
}

fn open(mut trip: Trip, smoke: bool, leave: impl FnOnce(Trip) -> Result<()> + Send) -> Result<()> {
    if !smoke {
        let online = trip.connected();
        trip.desk.menu.start("emberford.json", online)
    }
    play::run(trip, smoke, leave)
}

fn finish(trip: &Trip, out: Option<&Path>) -> Result<()> {
    if let Some(path) = out {
        trip.store(path)?
    }
    println!("{}", trip.game().report());
    Ok(())
}

fn slot(args: &mut Vec<String>) -> Result<usize> {
    let Some(i) = args.iter().position(|arg| arg == "--slot") else {
        return Ok(0);
    };
    let value = args.get(i + 1).ok_or_else(|| anyhow!("{USAGE}"))?;
    let slot = value.parse()?;
    args.drain(i..=i + 1);
    Ok(slot)
}

pub fn run(args: &[String]) -> Result<()> {
    let (look, args) = Look::parse(args, USAGE)?;
    let mut args = args.to_vec();
    let slot = slot(&mut args)?;
    match &args[..] {
        [op, rest @ ..] if op == "play" || op == "demo" || op == "smoke" => {
            let mut trip = Trip::new(&mission(rest)?, slot, look)?;
            if op == "play" {
                trip.pilot = Pilot::Local
            }
            launch(trip, op == "smoke", None)
        }
        [op, new, rest @ ..] if op == "record" => {
            let out = Some(Path::new(new));
            let mut trip = Trip::new(&mission(rest)?, slot, look)?;
            trip.pilot = Pilot::Local;
            launch(trip, false, out)
        }
        [op, file, new] if op == "resume" => {
            let out = Some(Path::new(new));
            let mut trip = replay(saved(file)?, slot, look)?;
            trip.seek(trip.record.as_ref().map_or(0, |save| save.tick))?;
            (trip.record, trip.pilot) = (None, Pilot::Local);
            ensure!(!trip.done(), "This expedition is over");
            launch(trip, false, out)
        }
        [op, file] if op == "replay" => launch(replay(saved(file)?, slot, look)?, false, None),
        [op, rest @ ..] if op == "host" || op == "join" => link::launch(op, rest, look),
        [op, tick, new, rest @ ..] if op == "capture" => {
            let mut trip = match rest {
                [flag, file] if flag == "--replay" => replay(saved(file)?, slot, look)?,
                _ => Trip::new(&mission(rest)?, slot, look)?,
            };
            trip.seek(tick.parse()?)?;
            still::save(trip, Path::new(new))
        }
        _ => bail!("{USAGE}"),
    }
}

fn replay(save: Save, slot: usize, look: Look) -> Result<Trip> {
    let mut trip = Trip::new(&save.mission, slot, look)?;
    trip.pilot = Pilot::Replay;
    trip.record = Some(save);
    Ok(trip)
}
