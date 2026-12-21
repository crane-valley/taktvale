use super::{
    diff::{Review, diff},
    project::*,
};
use crate::{
    director::{Anchors, Shot},
    gpu::Mode,
    math::*,
};
use anyhow::{Context, Result, bail, ensure};
use std::time::Duration;
use taktvale_action::{
    room3::{Beacon, Leg},
    space3::{METRE, Point},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selection {
    Shot(usize),
    Bird(usize),
    Prop(usize),
    Leg(usize),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Shots,
    Birds,
    Props,
    Route,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Eye(usize),
    Look(usize),
    Position(usize),
    Fov,
    Roll,
    Duration,
    XMove,
    ZMove,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Select(Selection),
    Page(Tab),
    Add,
    Remove,
    Duplicate,
    Undo,
    Redo,
    Begin,
    Back,
    Forward,
    Play,
    End,
    Seek,
    Move,
    Value(Field),
    Light,
    Mode(Mode),
    Kind,
    Jump,
    Marks,
    Bind(bool),
    Import,
    Accept,
    Reject,
    Save,
    Capture,
    Home,
    NextShot,
}

#[derive(Clone)]
pub struct Snapshot {
    pub p: Project,
    pub selected: Selection,
    pub page: Tab,
}
impl Snapshot {
    pub fn camera_mut(&mut self) -> &mut Shot {
        let name = &self.p.camera;
        self.p
            .cameras
            .shots
            .iter_mut()
            .find(|s| s.name == *name)
            .unwrap()
    }
    pub fn anchors(&self, at: Point) -> Anchors {
        self.p.anchors(at)
    }
    pub fn location(&self) -> Option<Point> {
        match self.selected {
            Selection::Bird(i) => Some(self.p.beacons[i].at),
            Selection::Prop(i) => Some(self.p.props[i].at),
            _ => None,
        }
    }
    pub fn move_to(&mut self, p: Point) {
        match self.selected {
            Selection::Bird(i) => self.p.beacons[i].at = p,
            Selection::Prop(i) => self.p.props[i].at = p,
            _ => {}
        }
    }
    pub fn value(&self, field: Field) -> f32 {
        let shot = self.p.shot().unwrap();
        match field {
            Field::Eye(i) => shot.eye.offset[i],
            Field::Look(i) => shot.target.offset[i],
            Field::Position(i) => self.location().unwrap()[i] as f32 / METRE as f32,
            Field::Fov => shot.fov_y,
            Field::Roll => shot.roll,
            _ => {
                let Selection::Leg(i) = self.selected else {
                    return 0.;
                };
                let l = &self.p.route[i];
                match field {
                    Field::Duration => l.ticks as f32,
                    Field::XMove => l.x as f32,
                    _ => l.z as f32,
                }
            }
        }
    }
    pub fn set(&mut self, field: Field, v: f32) -> Result<()> {
        ensure!(v.is_finite(), "Enter a finite number");
        match field {
            Field::Eye(i) => self.camera_mut().eye.offset[i] = v,
            Field::Look(i) => self.camera_mut().target.offset[i] = v,
            Field::Fov => self.camera_mut().fov_y = v,
            Field::Roll => self.camera_mut().roll = v,
            Field::Position(i) => {
                let mut p = self.location().context("Select an object")?;
                p[i] = (v * METRE as f32).round() as i64;
                self.move_to(p);
            }
            _ => {
                let Selection::Leg(i) = self.selected else {
                    bail!("Select a route leg")
                };
                let l = &mut self.p.route[i];
                ensure!(v.fract() == 0., "Use a whole number");
                match field {
                    Field::Duration => {
                        l.ticks = v as u16;
                        self.trim_tick();
                    }
                    Field::XMove => l.x = v as i8,
                    _ => l.z = v as i8,
                }
            }
        }
        Ok(())
    }
    fn trim_tick(&mut self) {
        let n: u32 = self.p.route.iter().map(|l| u32::from(l.ticks)).sum();
        self.p.tick = self.p.tick.min(n.saturating_sub(1));
    }
    pub fn bind(&mut self, eye: bool, at: Point) -> Result<()> {
        let anchors = self.anchors(at);
        let shot = self.camera_mut();
        let point = if eye { &mut shot.eye } else { &mut shot.target };
        let pos = point.resolve(&anchors)?;
        point.anchor = match point.anchor.as_str() {
            "origin" => "traveller",
            "traveller" => "focus",
            _ => "origin",
        }
        .into();
        point.offset = (pos - anchors[&point.anchor]).array();
        Ok(())
    }
    fn add(&mut self, at: Point, duplicate: bool) -> Result<()> {
        match self.page {
            Tab::Shots => {
                let mut shot = self.p.shot()?.clone();
                let names = &self.p.cameras.shots;
                shot.name = (1..=9)
                    .map(|k| format!("take-{k}"))
                    .find(|v| !names.iter().any(|s| s.name == *v))
                    .context("No available shot")?;
                self.p.camera.clone_from(&shot.name);
                self.selected = Selection::Shot(names.len());
                self.p.cameras.shots.push(shot);
            }
            Tab::Birds => {
                let id = (1..=16)
                    .find(|&id| self.p.beacons.iter().all(|b| b.id != id))
                    .context("No available bird")?;
                let mut p = at;
                p[1] += METRE;
                if duplicate && let Some(old) = self.location() {
                    p = old;
                    p[0] += METRE;
                }
                self.selected = Selection::Bird(self.p.beacons.len());
                self.p.beacons.push(Beacon { id, at: p });
            }
            Tab::Props => {
                let id = (1..=255)
                    .find(|&id| self.p.props.iter().all(|b| b.id != id))
                    .context("No available prop")?;
                let mut prop = Prop {
                    id,
                    kind: Kind::Jade,
                    at,
                };
                if duplicate && let Selection::Prop(i) = self.selected {
                    prop = self.p.props[i];
                    prop.id = id;
                    prop.at[0] += if prop.kind == Kind::Stone {
                        2 * METRE
                    } else {
                        METRE
                    };
                } else {
                    prop.at[0] += METRE;
                }
                self.selected = Selection::Prop(self.p.props.len());
                self.p.props.push(prop);
            }
            Tab::Route => {
                let mut leg = Leg {
                    ticks: 30,
                    x: 0,
                    z: 0,
                    jump: false,
                };
                let mut index = self.p.route.len();
                if duplicate && let Selection::Leg(i) = self.selected {
                    leg = self.p.route[i].clone();
                    index = i + 1;
                }
                self.selected = Selection::Leg(index);
                self.p.route.insert(index, leg);
                self.p.tick = self.p.route[..index]
                    .iter()
                    .map(|l| u32::from(l.ticks))
                    .sum();
            }
        }
        Ok(())
    }
    fn remove(&mut self) -> Result<()> {
        match self.selected {
            Selection::Shot(i) => {
                ensure!(self.p.cameras.shots.len() > 1, "Keep one camera");
                self.p.cameras.shots.remove(i);
                self.selected = Selection::Shot(0);
                self.p.camera.clone_from(&self.p.cameras.shots[0].name);
            }
            Selection::Bird(i) => {
                ensure!(self.p.beacons.len() > 1, "Keep one bird");
                self.p.beacons.remove(i);
                self.selected = Selection::Bird(0);
            }
            Selection::Prop(i) => {
                self.p.props.remove(i);
                if self.p.props.is_empty() {
                    self.page = Tab::Shots;
                    self.selected = Selection::Shot(active(&self.p));
                } else {
                    self.selected = Selection::Prop(0);
                }
            }
            Selection::Leg(i) => {
                ensure!(self.p.route.len() > 1, "Keep one leg");
                self.p.route.remove(i);
                self.trim_tick();
                self.selected = Selection::Leg(i.min(self.p.route.len() - 1));
            }
        }
        Ok(())
    }
}

pub fn active(p: &Project) -> usize {
    p.cameras
        .shots
        .iter()
        .position(|s| s.name == p.camera)
        .unwrap()
}
pub fn leg_start(p: &Project, index: usize) -> u32 {
    p.route[..index].iter().map(|l| u32::from(l.ticks)).sum()
}
pub struct Editor {
    pub s: Session,
    pub selected: Selection,
    pub page: Tab,
    pub mode: Mode,
    pub marks: bool,
    pub playing: bool,
    pub offset: usize,
    pub status: String,
    pub undo: Vec<Snapshot>,
    pub redo: Vec<Snapshot>,
    pub saved: String,
    pub pending: Option<Review>,
    clock: u64,
}
impl Editor {
    pub fn new(s: Session) -> Self {
        let selected = Selection::Shot(active(&s.project));
        Self {
            selected,
            page: Tab::Shots,
            mode: Mode::Colour,
            playing: false,
            marks: false,
            clock: 0,
            offset: 0,
            undo: vec![],
            redo: vec![],
            status: "Ready".into(),
            pending: None,
            saved: s.project.id(),
            s,
        }
    }
    pub fn p(&self) -> &Project {
        &self.s.project
    }
    pub fn position(&self) -> Point {
        self.s.play.state().body.feet().world()
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            p: self.p().clone(),
            selected: self.selected,
            page: self.page,
        }
    }
    pub fn restore(&mut self, v: Snapshot) -> Result<()> {
        self.playing = false;
        self.s.replace(v.p)?;
        let moved = self.page != v.page || self.selected != v.selected;
        self.selected = v.selected;
        self.page = v.page;
        if moved {
            self.reveal();
        }
        Ok(())
    }
    fn reveal(&mut self) {
        let index = match self.selected {
            Selection::Shot(i) | Selection::Bird(i) | Selection::Prop(i) | Selection::Leg(i) => i,
        };
        let rows = super::ui::ROWS;
        self.offset = self
            .offset
            .clamp((index + 1).saturating_sub(rows), index)
            .min(self.count().saturating_sub(rows));
    }
    pub fn review(&mut self, patch: Patch) -> Result<()> {
        ensure!(self.pending.is_none(), "Review the current patch first");
        self.playing = false;
        let before = self.snapshot();
        let n = patch.edits.len();
        self.s.patch(patch)?;
        self.page = Tab::Shots;
        self.selected = Selection::Shot(active(self.p()));
        self.reveal();
        let fields = diff(&before.p, self.p());
        self.pending = Some(Review {
            before,
            edits: n,
            fields,
            offset: 0,
        });
        self.status = "Previewing inbox.json    Enter to accept    Esc to discard".into();
        Ok(())
    }
    pub fn decide(&mut self, keep: bool) -> Result<()> {
        let before = self.pending.take().context("No pending patch")?.before;
        if keep {
            self.remember(before);
            self.status = "Accepted inbox.json    Ctrl+Z to undo".into();
        } else {
            self.restore(before)?;
            self.status = "Discarded inbox.json".into();
        }
        Ok(())
    }
    pub fn remember(&mut self, before: Snapshot) {
        if self.p() != &before.p {
            if self.undo.len() >= 64 {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.redo.clear();
            self.status = "Edited".into();
        }
    }
    pub fn view(&self) -> Result<Lens> {
        self.p().shot()?.lens(&self.p().anchors(self.position()))
    }
    pub fn change(&mut self, after: Snapshot) -> Result<()> {
        let before = self.snapshot();
        self.restore(after)?;
        self.remember(before);
        Ok(())
    }
    pub fn count(&self) -> usize {
        match self.page {
            Tab::Shots => self.p().cameras.shots.len(),
            Tab::Birds => self.p().beacons.len(),
            Tab::Props => self.p().props.len(),
            Tab::Route => self.p().route.len(),
        }
    }
    pub fn update(&mut self, elapsed: Duration) -> Result<()> {
        if !self.playing {
            return Ok(());
        }
        self.clock += elapsed.as_nanos().min(250_000_000) as u64 * 60;
        let steps = (self.clock / 1_000_000_000) as u32;
        self.clock %= 1_000_000_000;
        let last = self.s.track.last();
        let target = (self.p().tick + steps).min(last);
        self.s.seek(target)?;
        if target == last {
            self.playing = false;
            self.status = "End of route".into();
        }
        Ok(())
    }
    pub fn handle(&mut self, cmd: Command) -> Result<()> {
        use Command::*;
        ensure!(
            !matches!(cmd, Remove | Duplicate) || self.count() != 0,
            "Select an item first"
        );
        if !matches!(cmd, Play | Mode(_) | Marks | Light) {
            self.playing = false;
        }
        let mut after = self.snapshot();
        let tick = self.p().tick;
        let last = self.s.track.last();
        match cmd {
            Play => {
                if !self.playing && tick == last {
                    self.s.seek(0)?;
                }
                self.clock = 0;
                self.playing = !self.playing;
                self.status = if self.playing { "Preview" } else { "Paused" }.into();
            }
            Begin => self.s.seek(0)?,
            End => self.s.seek(last)?,
            Back => self.s.seek(tick.saturating_sub(1))?,
            Forward => self.s.seek((tick + 1).min(last))?,
            Mode(m) => self.mode = m,
            Marks => self.marks = !self.marks,
            Page(t) => {
                self.page = t;
                self.offset = 0;
                match t {
                    Tab::Shots => self.selected = Selection::Shot(active(self.p())),
                    Tab::Birds => self.selected = Selection::Bird(0),
                    Tab::Props if !self.p().props.is_empty() => self.selected = Selection::Prop(0),
                    Tab::Props => self.selected = Selection::Shot(active(self.p())),
                    Tab::Route => {
                        self.selected = Selection::Leg(
                            self.p()
                                .route
                                .iter()
                                .enumerate()
                                .rfind(|(i, _)| leg_start(self.p(), *i) <= tick)
                                .unwrap()
                                .0,
                        )
                    }
                }
                self.reveal();
            }
            Select(item) => {
                match item {
                    Selection::Shot(i) => {
                        self.page = Tab::Shots;
                        let name = self.p().cameras.shots[i].name.clone();
                        self.s.apply([Edit::Activate { name }])?;
                    }
                    Selection::Prop(_) => self.page = Tab::Props,
                    Selection::Bird(_) => self.page = Tab::Birds,
                    Selection::Leg(i) => {
                        self.page = Tab::Route;
                        self.s.seek(leg_start(self.p(), i))?;
                    }
                }
                self.selected = item;
                self.reveal();
            }
            NextShot => {
                return self.handle(Select(Selection::Shot(
                    (active(self.p()) + 1) % self.p().cameras.shots.len(),
                )));
            }
            Undo | Redo => {
                let stack = if cmd == Undo {
                    &mut self.undo
                } else {
                    &mut self.redo
                };
                let Some(previous) = stack.pop() else {
                    return Ok(());
                };
                let now = self.snapshot();
                self.restore(previous)?;
                if cmd == Undo {
                    self.redo.push(now);
                    self.status = "Undone".into();
                } else {
                    self.undo.push(now);
                    self.status = "Redone".into();
                }
            }
            _ => {
                match cmd {
                    Light => after.p.light = after.p.light.next(),
                    Add | Duplicate => after.add(self.position(), cmd == Duplicate)?,
                    Remove => after.remove()?,
                    Bind(eye) => after.bind(eye, self.position())?,
                    Home => {
                        let init = Project::example(self.p().garden)?;
                        let mut shot = init
                            .cameras
                            .shots
                            .iter()
                            .find(|v| v.name == after.p.camera)
                            .unwrap_or(&init.cameras.shots[0])
                            .clone();
                        shot.name = after.p.camera.clone();
                        *after.camera_mut() = shot;
                    }
                    Kind => {
                        if let Selection::Prop(i) = self.selected {
                            let prop = &mut after.p.props[i];
                            prop.kind = prop.kind.next();
                        }
                    }
                    Jump => {
                        if let Selection::Leg(i) = self.selected {
                            let l = &mut after.p.route[i];
                            l.jump = !l.jump;
                        }
                    }
                    _ => bail!("Use the interactive control"),
                }
                self.change(after)?;
            }
        }
        Ok(())
    }
}
