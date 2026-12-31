pub(crate) mod alder;
mod host;
mod mill;
mod online;
mod panel;
use crate::game_text::Message as M;
use panel::Notice;
pub(crate) mod places;
mod props;
mod settings;
mod still;
#[cfg(test)]
pub(crate) mod tests;

use crate::{
    Key,
    desk::Desk,
    gpu::{Easel, Frame, Land, Mode, Page},
    look::Look,
    math::*,
    menu::{Cue, Menu},
    mesh::*,
    play,
};
use anyhow::{Context, Result, bail, ensure};
use play::Game;
const FAIR: &str = include_str!("../../scenes/alder-fair.json");
use std::{fs::File, io::Write, path::Path, slice, time::Duration};
use taktvale_settlement::{
    host::{Race, Role, Store, Village as _, found},
    *,
};

#[derive(Clone, Copy, Default)]
struct Pose {
    yaw: f32,
    walk: u8,
    work: u8,
    from: V,
}
pub(crate) struct Village {
    desk: Desk,
    world: Camp,
    props: props::Lots,
    poses: [Pose; 4],
    seat: usize,
    target: usize,
    item: usize,
    frames: u32,
    budget: u64,
    help: bool,
    cutaway: bool,
    inspecting: bool,
    message: Option<Notice>,
    ttl: u16,
    count: u64,
    script: Option<Plan>,
    record: Option<Plan>,
    host: Option<host::Host>,
    link: Option<crate::online::Link>,
    full: bool,
    clock: u32,
    ready: u32,
}

use crate::project::{plan, simulate};
fn starting(args: &[String]) -> Result<Plan> {
    let mut p = plan(args)?;
    if args.is_empty() {
        p.inputs.clear();
    }
    Ok(p)
}

impl Village {
    fn replay(p: &Plan, n: usize, look: Look) -> Result<Self> {
        Ok(Self::new(simulate(p, n)?, n as u64, look))
    }
    fn new(world: Camp, count: u64, look: Look) -> Self {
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
        let menu = Menu::silent(settings::BINDINGS).with_dialogue(
            &M::Tale,
            &[
                (
                    &M::VoiceOne,
                    &M::Telling {
                        actor: crate::game_text::Gender::Male,
                        count: 5,
                    },
                ),
                (&M::VoiceTwo, &M::Answer),
            ],
        );
        Self {
            desk: Desk::new(menu, camera, look),
            world,
            props,
            poses,
            seat: 0,
            target: 0,
            item: 0,
            frames: 0,
            budget: 0,
            help: false,
            cutaway: true,
            inspecting: false,
            message: None,
            ttl: 0,
            count,
            script: None,
            record: None,
            host: None,
            link: None,
            full: false,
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
    pub fn lens(&self, aspect: f32) -> Lens {
        let p = self.focus();
        if self.desk.camera.view == View::Fixed {
            let away = V(0.05, 1., 0.46).unit();
            let eye = p + away * self.desk.camera.radius * 2.53;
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
            let mut lens = self.desk.camera.lens(p - Y * 0.666, p, aspect);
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
    fn racing(&self) -> bool {
        self.race().is_some()
    }
    fn race(&self) -> Option<Race> {
        self.link.as_ref().and_then(|link| link.race)
    }
    fn watching(&self) -> bool {
        self.link.as_ref().is_some_and(|s| s.role == Role::Observer)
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
            if reply.status == Status::Committed {
                self.desk.menu.cue(match r.effect {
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
        if let Some(link) = &mut self.link {
            if let Some(race) = link.race
                && !matches!(input, Input::Issue(order) if race.allows(&self.world,order))
            {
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
                self.desk.paused = true;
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
            self.desk.paused = true;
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
            Key::E if (100..FIRST_BUILDING).contains(&id) => self.order(Task::Gather(id)),
            Key::T if !(100..FIRST_BUILDING).contains(&id) => self.order(Task::Give {
                to: id,
                item,
                count: 1,
            }),
            Key::R if id >= FIRST_BUILDING => self.order(Task::Take {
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
        let front = (-Z).offset(if self.desk.camera.view == View::Fixed {
            0.
        } else {
            self.desk.camera.azimuth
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
            let step = self.desk.controls.steps(self.desk.camera);
            if step != [0; 2] {
                self.order(Task::Walk(step))?;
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
        draw: impl FnOnce(&Frame<'_>) -> R,
    ) -> R {
        self.frame_at(mode, lens, markers, hud, [1280, 720], draw)
    }

    fn frame_at<R>(
        &self,
        mode: Mode,
        lens: Lens,
        markers: bool,
        hud: bool,
        size: [u32; 2],
        draw: impl FnOnce(&Frame<'_>) -> R,
    ) -> R {
        let moving = props::compose(self, mode, markers);
        let hud = hud && !self.desk.menu.visible();
        let overlay = if hud && !self.desk.hide && !self.desk.look.clean && mode != Mode::Depth {
            panel::draw(self, lens, size).0
        } else {
            vec![]
        };
        draw(&Frame {
            look: self.desk.look,
            menu: self.desk.menu.visible().then_some(&self.desk.menu),
            lens,
            focus: self.focus(),
            cutaway: f32::from(u8::from(self.cutaway)),
            seconds: self.seconds(),
            mode,
            pages: slice::from_ref(&self.props.page),
            moving: &moving,
            overlay: &overlay,
        })
    }
}

impl play::Game for Village {
    const TITLE: &'static str = "Taktvale  |  Alder Reach";

    fn land(lean: bool) -> Land {
        alder::build(lean).into()
    }
    fn desk(&self) -> &Desk {
        &self.desk
    }
    fn desk_mut(&mut self) -> &mut Desk {
        &mut self.desk
    }
    fn tick(&self) -> u32 {
        self.frames
    }
    fn marker(&self) -> u64 {
        self.count
    }
    fn busy(&self) -> bool {
        if let Some(link) = &self.link {
            return link.busy();
        }
        self.host.as_ref().is_some_and(|h| h.busy)
    }
    fn connected(&self) -> bool {
        self.link.is_some()
    }
    fn picture<R>(&self, size: [u32; 2], draw: impl FnOnce(&Frame<'_>) -> R) -> Result<R> {
        let lens = self.lens(size[0] as f32 / size[1] as f32);
        let markers = !self.desk.look.clean;
        Ok(self.frame_at(self.desk.mode, lens, markers, true, size, draw))
    }
    fn button(&mut self, key: Key) -> Result<()> {
        if self.desk.button(key) {
            if key == Key::F11 {
                self.flash(Notice::Rate(self.desk.look.fps))
            }
            return Ok(());
        }
        match key {
            Key::P if !self.full => self.desk.paused = !self.desk.paused,
            Key::H => {
                self.help = !self.help;
                self.desk.hide = false;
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
            Key::Q => self.target = (self.target + 1) % self.targets().len().max(1),
            Key::Tab if !self.racing() => self.item = (self.item + 1) % ITEMS.len(),
            Key::Period if self.desk.paused && self.script.is_some() => {
                self.next()?;
                for p in &mut self.poses {
                    p.walk = 0;
                }
            }
            _ if self.script.is_some() || self.desk.paused || self.watching() => {}
            Key::J if self.connected() => self.flash(M::HostTime),
            Key::E | Key::R | Key::T => self.interact(key)?,
            Key::F => self.order(Task::Eat)?,
            Key::B => self.order(Task::Craft(Item::Board))?,
            Key::X => self.order(Task::Craft(Item::Axe))?,
            Key::V => self.build(Structure::Storehouse)?,
            Key::G => self.build(Structure::Hearth)?,
            Key::N => self.build(Structure::Cabin)?,
            Key::J => self.submit(Input::Advance(600))?,
            Key::U => {
                if let Some(i) = self
                    .world
                    .regions()
                    .iter()
                    .position(|r| r.mode == taktvale_settlement::Mode::Unloaded)
                {
                    self.submit(Input::Set {
                        chunk: i as u8,
                        mode: taktvale_settlement::Mode::Active,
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
        self.poll_link()?;
        if let Some(h) = &mut self.host
            && let Some(p) = h.poll()?
        {
            self.accept(p);
        }
        if !self.desk.paused {
            self.budget += dt.as_nanos().min(1_000_000_000) as u64 * 60;
            while self.budget >= 1_000_000_000 && !self.desk.paused {
                self.budget -= 1_000_000_000;
                self.step()?;
            }
        }
        if self.desk.paused {
            self.budget = 0;
        }
        Ok(())
    }
}

fn launch(mut g: Village, smoke: bool, record: Option<&Path>) -> Result<()> {
    if !smoke {
        g.desk.menu.start("alder-reach.json", g.connected());
    }
    play::run(g, smoke, |g| finish(g, record))
}

fn finish(mut g: Village, record: Option<&Path>) -> Result<()> {
    if let Some(host) = &mut g.host
        && let Some(result) = host.finish()?
    {
        g.accept(result);
    }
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

fn durable(store: Store, look: Look) -> Result<()> {
    let mut g = Village::new(store.camp().clone(), store.cursor(), look);
    g.host = Some(host::Host::start(store)?);
    g.desk.paused = true;
    launch(g, false, None)
}

pub fn run(look: Look, args: &[String]) -> Result<()> {
    match args {
        [op, addr, seat] if op == "join" || op == "join-smoke" => {
            online::join(look, addr, seat, op == "join-smoke")
        }
        [op, addr, path, rest @ ..] if op == "host" || op == "host-smoke" => {
            online::host(look, addr, path, Some(rest), op == "host-smoke")
        }
        [op, addr, path] if op == "rehost" => online::host(look, addr, path, None, false),
        [op] if op == "fair" => {
            print!("{FAIR}");
            Ok(())
        }
        [op, rest @ ..] if op == "play" || op == "demo" || op == "smoke" => {
            let demo = op == "demo";
            let p = if demo { plan(rest)? } else { starting(rest)? };
            let n = if demo { 0 } else { p.inputs.len() };
            let mut g = Village::replay(&p, n, look)?;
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
            let mut g = Village::replay(&p, n, look)?;
            g.record = Some(p);
            g.desk.paused = true;
            launch(g, false, Some(Path::new(path)))
        }
        [op, path, rest @ ..] if op == "new" => {
            let p = starting(rest)?;
            let mut store = found(&p.map)?.create(Path::new(path))?;
            store.run_plan(&p, p.inputs.len())?;
            durable(store, look)
        }
        [op, path] if op == "resume" => durable(Store::open(Path::new(path))?, look),
        _ => still::run(look, args),
    }
}
