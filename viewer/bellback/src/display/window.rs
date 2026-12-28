//! Play the expedition journal without advancing on paint events.
pub(crate) mod road;
mod settings;
use super::link::{Link, Notice};
use super::{Playback, Session, finish, frame, ground, keys::Keys, layers, startup};
use crate::game_text::{Gender, Message as M};
use crate::player_services::Menu;
use crate::{
    Camera, Mode,
    branch::Control,
    hud,
    pacing::{self, Pacer, Wake},
    party::Job,
    ticks::Clock,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use taktvale_d3d12::{
    Presentation, Validation,
    stage::{DeviceStart, Stage},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

struct View {
    stage: Stage,
    window: Arc<Window>,
}

struct Player<S> {
    session: S,
    tape: Playback,
    first: u32,
    last: u32,
    camera: Camera,
    paused: bool,
    control: Option<Control>,
    guide: bool,
    link: Option<Link>,
    keys: Keys,
    menu: Menu,
    hints: bool,
    active: bool,
    marks: bool,
    zones: bool,
    size: [u32; 2],
    drag: bool,
    cursor: Option<[f64; 2]>,
    clock: Clock,
    pacer: Pacer,
    frames: u64,
    occluded: u64,
    smoke: bool,
    ready: Option<startup::Ready>,
    view: Option<View>,
    error: Option<anyhow::Error>,
}

impl<S: std::ops::Deref<Target = Session>> Player<S> {
    fn new(session: S, mut tape: Playback, start: Option<&str>, smoke: bool) -> Result<Self> {
        let (first, last) = if session.scene.expedition {
            (0, session.take.local().tick)
        } else {
            (
                session
                    .take
                    .marks
                    .entry
                    .context("The expedition has no encounter")?,
                session.take.marks.last.context("No last boundary")?,
            )
        };
        let (at, camera) = match start {
            Some(id) => session.camera(id)?,
            None => (first, session.scene.camera),
        };
        tape.seek(&session.take, at)?;
        Ok(Self {
            menu: Menu::silent(settings::BINDINGS).with_dialogue(
                M::Tale,
                &[
                    (
                        M::VoiceOne,
                        M::Telling {
                            actor: Gender::Female,
                            count: 3,
                        },
                    ),
                    (M::VoiceTwo, M::Answer),
                ],
            ),
            tape,
            first,
            last,
            camera,
            paused: start.is_some(),
            control: None,
            guide: false,
            link: None,
            keys: Keys::default(),
            hints: true,
            active: false,
            marks: session.scene.indicators,
            zones: false,
            size: if smoke {
                [480, 270]
            } else {
                session.scene.size
            },
            drag: false,
            cursor: None,
            clock: Clock::default(),
            pacer: Pacer::default(),
            frames: 0,
            occluded: 0,
            smoke,
            ready: None,
            view: None,
            error: None,
            session,
        })
    }

    fn done(&self) -> bool {
        if let Some(link) = &self.link {
            link.ended
        } else if let Some(control) = &self.control {
            !control.active(&self.tape)
        } else {
            self.tape.boundary() == self.last
        }
    }
    fn take(&mut self) -> Result<()> {
        self.control = Some(Control::begin(
            &self.tape,
            self.session.scene.seat,
            self.session.scene.expedition,
        )?);
        self.camera = self.camera.controlled();
        self.paused = true;
        self.marks = true;
        self.pacer.invalidate();
        Ok(())
    }

    fn input(&mut self, code: KeyCode, pressed: bool) -> Result<()> {
        if let Some(link) = &self.link {
            match code {
                KeyCode::KeyH if pressed => self.hints = !self.hints,
                KeyCode::KeyV | KeyCode::F3 | KeyCode::Home if pressed => {
                    self.key(code)?;
                    self.link.as_ref().unwrap().orbit(self.camera.azimuth);
                }
                _ => link.key(code, pressed),
            }
            self.pacer.invalidate();
        } else if self.control.is_some() {
            if !self.guide && self.keys.handle(code, pressed) {
                if pressed && self.paused && !self.done() {
                    self.paused = false;
                    self.clock.reset();
                    self.pacer.invalidate();
                }
                return Ok(());
            }
            if !pressed {
                return Ok(());
            }
            match code {
                KeyCode::KeyH => self.hints = !self.hints,
                KeyCode::KeyG if !self.done() => {
                    self.guide = !self.guide;
                    self.release();
                    if self.guide {
                        self.paused = false;
                    }
                }
                KeyCode::Tab if !self.done() => {
                    self.paused = !self.paused;
                    self.release();
                }
                KeyCode::KeyV | KeyCode::F3 | KeyCode::Home => return self.key(code),
                _ => return Ok(()),
            }
            self.pacer.invalidate();
        } else if pressed {
            self.key(code)?;
        }
        Ok(())
    }

    fn advance(&mut self, steps: u32) -> Result<()> {
        if let Some(control) = &mut self.control {
            for _ in 0..steps {
                if !control.active(&self.tape) {
                    break;
                }
                let game = self.tape.trip.game();
                let input = if self.guide {
                    None
                } else {
                    let input = self.keys.command(self.camera.azimuth, game.state().stage);
                    Some(crate::branch::steer(game, self.session.scene.seat, input)?)
                };
                control.turn(&mut self.tape, input)?;
                settings::committed(&mut self.menu, &self.tape, self.session.scene.seat);
            }
        } else {
            let t = (self.tape.boundary() + steps).min(self.last);
            self.tape.seek_observed(&self.session.take, t, |row| {
                settings::committed(
                    &mut self.menu,
                    row,
                    self.session.followed_seat(row, self.camera),
                );
            })?;
        }
        Ok(())
    }

    fn activity(&self) -> taktvale_windows::player::Activity {
        let visible = self.pacer.available(true)
            && !self
                .view
                .as_ref()
                .is_some_and(|v| v.window.is_minimized() == Some(true));
        self.menu.activity(
            self.active,
            visible,
            self.pacer.suspended,
            Some(self.session.scene.fps),
        )
    }

    fn state(&self) -> pacing::Playback {
        let activity = self.activity();
        pacing::Playback {
            fps: if self.smoke { Some(30) } else { activity.fps },
            paused: self.link.is_some()
                || (!self.smoke && (!activity.simulate || self.paused || self.done())),
        }
    }

    fn wake(&self, now: Instant) -> Wake {
        if self.smoke && self.link.is_some() && self.frames >= 6 {
            return Wake::Idle;
        }
        self.pacer
            .wake(now, self.smoke || self.activity().present, self.state())
    }

    fn release(&mut self) {
        self.menu.blur();
        self.clock.reset();
        self.keys = Keys::default();
        if let Some(link) = &self.link {
            link.release();
        }
        self.drag = false;
        self.cursor = None;
    }

    fn seek(&mut self, t: u32) -> Result<()> {
        self.tape
            .seek(&self.session.take, t.clamp(self.first, self.last))?;
        self.clock = Clock::default();
        self.paused = true;
        self.pacer.invalidate();
        Ok(())
    }

    fn key(&mut self, key: KeyCode) -> Result<()> {
        use KeyCode::*;
        let slots = [
            Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ];
        let now = self.tape.boundary();
        match key {
            Tab | Space => {
                if now == self.last {
                    self.seek(self.first)?;
                }
                self.paused = !self.paused;
                self.clock.reset();
            }
            ArrowLeft => self.seek(now.saturating_sub(1))?,
            ArrowRight => self.seek(now + 1)?,
            KeyR => {
                self.seek(self.first)?;
                self.camera = self.session.scene.camera;
                self.paused = false;
            }
            KeyV => self.marks = !self.marks,
            KeyH => self.hints = !self.hints,
            F3 => self.zones = !self.zones,
            Home => self.camera = self.session.scene.camera,
            _ => {
                let Some(index) = slots.iter().position(|&v| v == key) else {
                    return Ok(());
                };
                let Some(shot) = self.session.scene.shots.get(index) else {
                    return Ok(());
                };
                let Some(at) = shot.resolve(&self.session.take.marks) else {
                    return Ok(());
                };
                self.camera = shot.view(&self.session.take.marks);
                self.seek(at)?;
            }
        }
        self.pacer.invalidate();
        Ok(())
    }

    fn open(&mut self, event: &ActiveEventLoop) -> Result<()> {
        self.pacer.suspended = false;
        self.pacer.reset();
        self.release();
        if self.view.is_some() {
            return Ok(());
        }
        let [w, h] = self.size;
        let attr = Window::default_attributes()
            .with_title("Taktvale   /   Bellback")
            .with_inner_size(PhysicalSize::new(w, h))
            .with_min_inner_size(PhysicalSize::new(320, 180))
            .with_active(!self.smoke)
            .with_visible(!self.smoke);
        let window = Arc::new(event.create_window(attr)?);
        if !self.smoke {
            self.menu.start("emberford.json", self.link.is_some());
            self.menu.display(&window);
        }
        let actual = window.inner_size();
        if !self.smoke && actual.width > 0 && actual.height > 0 {
            self.size = [actual.width, actual.height];
        }
        self.active = self.smoke || window.has_focus();
        let validation = if self.smoke {
            Validation::Debug
        } else {
            Validation::Off
        };
        let (stage, _) = startup::load(
            &self.session,
            Some(window.clone()),
            self.size,
            validation,
            false,
            self.ready.take(),
        )?;
        self.view = Some(View { stage, window });
        if let Some(link) = &mut self.link {
            link.start(self.camera.azimuth)?;
        }
        Ok(())
    }

    fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        if let Some(v) = &mut self.view {
            v.stage.resize(size)?
        }
        self.pacer.zero_size = size.contains(&0);
        if !self.pacer.zero_size {
            self.size = size;
        }
        self.pacer.reset();
        self.release();
        Ok(())
    }

    fn handle(&mut self, event: &ActiveEventLoop, message: WindowEvent) -> Result<()> {
        if self.smoke {
            return Ok(());
        }
        if self.active
            && matches!(
                message,
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }
            )
            && self.menu.mouse()
        {
            self.pacer.invalidate();
        }
        if self.active && self.menu.visible() && self.menu.pointer(&message, self.size) {
            if !self.menu.visible() {
                self.release();
            }
            self.pacer.invalidate();
            return Ok(());
        }
        match message {
            WindowEvent::CloseRequested => event.exit(),
            WindowEvent::Focused(active) => {
                self.active = active;
                self.release();
                if active {
                    self.pacer.reset();
                }
            }
            WindowEvent::Occluded(hidden) => {
                self.pacer.occluded = hidden;
                self.release();
                self.pacer.reset();
            }
            WindowEvent::Resized(s) => self.resize([s.width, s.height])?,
            WindowEvent::KeyboardInput {
                event: k,
                is_synthetic: false,
                ..
            } if self.active && !k.repeat => {
                if let PhysicalKey::Code(key) = k.physical_key {
                    let down = k.state.is_pressed();
                    let was_open = self.menu.visible();
                    match self.menu.input(key, down) {
                        None => {
                            if was_open != self.menu.visible() {
                                self.release();
                            }
                            self.pacer.invalidate();
                        }
                        Some(KeyCode::Escape) if down => event.exit(),
                        Some(code) => self.input(code, down)?,
                    }
                }
            }
            WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
                if self.menu.visible() => {}
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if self.active => {
                self.drag = self.menu.drag(self.drag, state == ElementState::Pressed);
            }
            WindowEvent::CursorMoved { position, .. } if self.active => {
                if let Some([x, y]) = self.cursor.replace([position.x, position.y])
                    && self.drag
                {
                    let sensitivity = self.menu.sensitivity();
                    let c = &mut self.camera;
                    c.azimuth =
                        (c.azimuth - (position.x - x) as f32 * 0.24 * sensitivity).rem_euclid(360.);
                    c.elevation =
                        (c.elevation + (position.y - y) as f32 * 0.18 * sensitivity).clamp(0., 85.);
                    if let Some(link) = &self.link {
                        link.orbit(c.azimuth);
                    }
                    self.pacer.invalidate();
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.active => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, v) => v,
                    MouseScrollDelta::PixelDelta(v) => v.y as f32 / 72.,
                };
                let c = &mut self.camera;
                c.distance = (c.distance * 0.89_f32.powf(d)).clamp(1., 40.);
                self.pacer.invalidate();
            }
            WindowEvent::RedrawRequested => self.draw(event)?,
            _ => {}
        }
        Ok(())
    }

    fn smoke_step(&mut self) -> Result<()> {
        if self.control.is_some() {
            if self.session.scene.expedition {
                if self.frames == 0 {
                    let key = match self.tape.trip.game().state().stage {
                        taktvale_action::frontier::Stage::Encounter => KeyCode::ShiftLeft,
                        _ => KeyCode::KeyE,
                    };
                    self.input(key, true)?;
                    self.input(key, false)?;
                    self.advance(1)?;
                    self.input(KeyCode::KeyG, true)?;
                    return self.advance(5);
                }
                return self.advance(6);
            }
            // Short tap before the next paint, a held attack and a release on focus loss.
            match self.frames {
                0 => {
                    self.input(KeyCode::ShiftLeft, true)?;
                    self.input(KeyCode::ShiftLeft, false)?;
                }
                1 => self.input(KeyCode::KeyW, true)?,
                2 => self.input(KeyCode::KeyJ, true)?,
                3 => {
                    self.release();
                    self.input(KeyCode::F3, true)?;
                }
                4 => self.input(KeyCode::F3, true)?,
                _ => {}
            }
            return self.advance(6);
        }
        match self.frames {
            1 => {
                if self.session.scene.expedition {
                    self.key(KeyCode::Digit4)?;
                }
                self.seek(self.session.take.marks.contact.unwrap_or(self.last))?;
            }
            2 => {
                self.resize([513, 297])?;
                self.key(KeyCode::ArrowLeft)?;
            }
            3 => {
                self.key(KeyCode::ArrowRight)?;
                self.key(KeyCode::F3)?;
            }
            4 => {
                self.resize([0, 0])?;
                ensure!(self.wake(Instant::now()) == Wake::Idle, "Zero-size paint");
                self.resize([480, 270])?;
                self.key(KeyCode::F3)?;
            }
            5 => self.seek(self.last)?,
            _ => {}
        }
        Ok(())
    }

    fn draw(&mut self, event: &ActiveEventLoop) -> Result<()> {
        let now = Instant::now();
        if self.wake(now) != Wake::Draw {
            return Ok(());
        }
        let state = self.state();
        if self.smoke && self.link.is_none() {
            self.smoke_step()?;
        } else if !state.paused {
            let steps = self.clock.turns(now, 60);
            self.advance(steps)?;
        }
        self.pacer.began(now, state);
        self.paint()?;
        if self.smoke && self.frames == 6 && self.link.is_none() {
            event.exit();
        }
        Ok(())
    }

    fn present(
        &mut self,
        t: u32,
        image: &crate::Image,
        overlay: Option<&crate::Mesh>,
    ) -> Result<()> {
        let view = self.view.as_mut().context("Missing window")?;
        let mut draw = frame(&self.session.scene, t, image);
        let panel = self.menu.visible().then(|| self.menu.overlay(self.size));
        if let Some(bytes) = &panel {
            draw.overlay = bytes;
        } else if let Some(mesh) = overlay {
            draw.overlay = &mesh.data;
        }
        let status = if self.zones || image.batch.vertices == 0 {
            view.stage.present(&draw)?
        } else {
            view.stage.present_posed(&draw, layers(image))?
        };
        match status {
            Presentation::Submitted => {}
            Presentation::Occluded => self.occluded += 1,
            Presentation::Suspended => anyhow::bail!("Visible stage suspended"),
        }
        self.frames += 1;
        Ok(())
    }
    fn paint(&mut self) -> Result<()> {
        let mode = if self.zones {
            Mode::Contact
        } else {
            Mode::Colour
        };
        let image = self
            .session
            .build(&self.tape, self.camera, self.size, mode, self.marks)?;
        let t = self.tape.boundary();
        let live = self.control.is_some();
        let party = self.link.as_ref().map(Link::status);
        let overland = self.session.scene.expedition
            && self.tape.trip.game().state().stage != taktvale_action::frontier::Stage::Encounter;
        let overlay = (!self.menu.visible() && (live || party.is_some() || overland)).then(|| {
            hud::draw_bound(
                &self.tape,
                image.seat,
                self.size,
                self.paused,
                hud::Hints {
                    visible: self.hints,
                    menu: Some(&self.menu),
                },
                (
                    match party {
                        Some(p) => hud::Driver::Party(p),
                        None if live => hud::Driver::Solo { guide: self.guide },
                        None => hud::Driver::Replay,
                    },
                    self.camera.azimuth,
                ),
            )
        });
        let ended = self.done();
        self.present(t, &image, overlay.as_ref())?;
        if !self.smoke {
            let view = self.view.as_ref().unwrap();
            use crate::game_text::{Message as M, line};
            let tag = self.menu.language().tag();
            let label = hud::summary(&self.tape, tag);
            let title = if self.zones {
                M::Zones
            } else if self.session.scene.expedition {
                M::Literal("Emberford")
            } else {
                M::Boss
            }
            .render(tag);
            let status = if ended {
                M::End
            } else if self.paused {
                M::Paused
            } else if self.guide {
                M::Guide
            } else if live {
                M::Play
            } else {
                M::Watch
            }
            .render(tag);
            let keys = self.menu.legend();
            let options = keys.key("F4");
            let hint = M::prompt(keys.key("H"), &M::Help);
            let guide = M::prompt(keys.key("G"), &M::GuideToggle);
            let settings = if !keys.is_gamepad() {
                M::prompt(options, &M::Settings)
            } else {
                M::prompt(options, &M::SettingsExit)
            };
            let quit = if keys.is_gamepad() {
                M::Literal("")
            } else if party.is_some() {
                M::prompt("ESC", &M::Leave)
            } else {
                M::prompt("ESC", &M::SaveExit)
            };
            if let Some(s) = party {
                let mode = if ended {
                    M::Saved
                } else if s.waiting {
                    M::Waiting
                } else if s.guide {
                    M::Guide
                } else {
                    M::Play
                }
                .render(tag);
                let help = line(tag, &[guide, hint, settings, quit]);
                view.window.set_title(&format!(
                    "Taktvale  /  {title}  ·  P{}  ·  {mode} {t}  ·  {label}  ·  {help}",
                    self.session.scene.seat + 1
                ));
            } else if live {
                let help = line(
                    tag,
                    &[
                        guide,
                        M::prompt(keys.key("TAB"), &M::Pause),
                        hint,
                        settings,
                        quit,
                    ],
                );
                view.window.set_title(&format!(
                    "Taktvale  /  {title}  ·  {status} {t}  ·  {label}  ·  {help}"
                ));
            } else {
                let help = line(
                    tag,
                    &[
                        M::prompt(keys.key("TAB"), &M::Pause),
                        M::prompt(keys.choose("← / →", "LT+LS/RS", "L2+L3/R3"), &M::Step),
                        M::prompt(
                            if keys.is_gamepad() {
                                keys.key("1-4")
                            } else {
                                "1–9"
                            },
                            &M::Shots,
                        ),
                        if !keys.is_gamepad() {
                            M::prompt("F3", &M::Contacts)
                        } else {
                            M::Literal("")
                        },
                        settings,
                        M::prompt(keys.key("V"), &M::Markers),
                        M::prompt(keys.key("R"), &M::Replay),
                    ],
                );
                view.window.set_title(&format!(
                    "Taktvale  /  {title}   ·   {status} {t} / {}   ·   {label}   ·   {help}",
                    self.last
                ));
            }
        }
        Ok(())
    }
    fn controls(&mut self, board: bool) -> Result<Option<KeyCode>> {
        if self.smoke || self.view.is_none() {
            return Ok(None);
        }
        let mut choice = None;
        if self.active && self.pacer.available(true) {
            let update = self.menu.poll(Instant::now(), board);
            if update.clear {
                self.release();
            }
            if update.redraw {
                self.pacer.invalidate();
            }
            for (key, down) in update.keys {
                if board {
                    if down {
                        choice = Some(key)
                    }
                } else {
                    self.input(key, down)?;
                    // These live transitions clear all holds, including this report.
                    if down
                        && self.control.is_some()
                        && self.link.is_none()
                        && matches!(key, KeyCode::Tab | KeyCode::KeyG)
                    {
                        break;
                    }
                }
            }
            if !board && (update.look != [0.; 2] || update.zoom != 0.) {
                let c = &mut self.camera;
                c.azimuth = (c.azimuth - update.look[0] * 142.).rem_euclid(360.);
                c.elevation = (c.elevation - update.look[1] * 98.).clamp(0., 85.);
                c.distance = (c.distance * 0.89_f32.powf(update.zoom)).clamp(1., 40.);
                if let Some(link) = &self.link {
                    link.orbit(c.azimuth);
                }
                self.pacer.invalidate();
            }
        }
        self.menu.display(&self.view.as_ref().unwrap().window);
        Ok(choice)
    }

    fn background_step(&mut self, now: Instant) -> Result<Option<Instant>> {
        if self.smoke || self.active && self.activity().present || self.state().paused {
            return Ok(None);
        }
        // A minimized window may receive no WM_PAINT at all.
        let steps = self.clock.turns(now, 60);
        if steps > 0 {
            self.advance(steps)?;
        }
        Ok(Some(now + std::time::Duration::from_nanos(16_666_667)))
    }

    fn schedule(&mut self, event: &ActiveEventLoop) -> Result<()> {
        if self.view.is_none() || event.exiting() {
            return Ok(());
        }
        if self.menu.exiting() {
            event.exit();
            return Ok(());
        }
        let maintenance = self.background_step(Instant::now())?;
        loop {
            let wake = self.wake(Instant::now());
            let mut policy = match wake {
                Wake::Idle => ControlFlow::Wait,
                Wake::At(due) => ControlFlow::WaitUntil(due),
                Wake::Draw if self.smoke => {
                    // A hidden window may never receive WM_PAINT.
                    self.draw(event)?;
                    if event.exiting() {
                        return Ok(());
                    }
                    continue;
                }
                Wake::Draw => {
                    self.view.as_ref().unwrap().window.request_redraw();
                    ControlFlow::Wait
                }
            };
            if let Some(next) = maintenance {
                policy = Menu::wake_by(policy, next);
            }
            if self.active && self.pacer.available(true) {
                policy = self.menu.deadline(policy)
            }
            event.set_control_flow(policy);
            return Ok(());
        }
    }

    fn stop(&mut self, event: &ActiveEventLoop, e: anyhow::Error) {
        self.error.get_or_insert(e);
        event.exit();
    }
}

impl<S: std::ops::Deref<Target = Session>> ApplicationHandler<Notice> for Player<S> {
    fn user_event(&mut self, event: &ActiveEventLoop, notice: Notice) {
        if event.exiting() {
            return;
        }
        if let Some(link) = &mut self.link {
            let new_row = self.active && matches!(notice, Notice::Row { .. });
            match link.update(notice, &mut self.tape) {
                Ok(false) => event.exit(),
                Ok(true) if self.smoke && link.ended => event.exit(),
                Ok(true) => {
                    if new_row {
                        settings::committed(&mut self.menu, &self.tape, self.session.scene.seat);
                    }
                    if self.smoke || self.activity().simulate {
                        self.pacer.invalidate();
                    }
                }
                Err(e) => self.stop(event, e),
            }
        }
    }
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if let Err(e) = self.open(event) {
            self.stop(event, e);
        }
    }
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.pacer.suspended = true;
        self.release();
    }
    fn window_event(&mut self, event: &ActiveEventLoop, _: WindowId, message: WindowEvent) {
        if !event.exiting()
            && let Err(e) = self.handle(event, message)
        {
            self.stop(event, e);
        }
    }
    fn about_to_wait(&mut self, event: &ActiveEventLoop) {
        if !event.exiting()
            && let Err(e) = self.controls(false).and_then(|_| self.schedule(event))
        {
            self.stop(event, e);
        }
    }
}

pub(crate) fn party(game: &Session, job: Job) -> Result<Value> {
    let smoke = job.smoke();
    let at = job.boundary().to_string();
    let mut player = Player::new(game, game.playback(&game.take)?, Some(&at), smoke)?;
    player.paused = false;
    player.marks = true;
    let events = EventLoop::<Notice>::with_user_event().build()?;
    player.link = Some(Link::new(job, events.create_proxy()));
    let run = events.run_app(&mut player);
    let link = player.link.as_mut().context("Missing party")?;
    let outcome = link.close();
    run?;
    if let Some(error) = player.error {
        return Err(error);
    }
    let mut report = outcome?;
    let t = player.tape.boundary();
    if link.ended {
        ensure!(
            report["end"]["boundary"] == t
                && report["end"]["trace"] == player.tape.trip.game().trace(),
            "Final view and recorded party diverged"
        );
    }
    if smoke {
        ensure!(
            link.ended && (1..=6).contains(&player.frames),
            "Party smoke test interrupted"
        );
    }
    let view = player.view.as_mut().context("Window did not open")?;
    report["display"] = json!({"frames":player.frames,"occluded":player.occluded,
        "size":player.size,"camera":player.camera,"last_applied":t,"smoke":smoke,
        "renderer":finish(&mut view.stage)?});
    Ok(report)
}

pub(crate) fn takeover(
    game: &Session,
    play: Playback,
    args: &[String],
    smoke: bool,
    device: Option<DeviceStart>,
) -> Result<Value> {
    use std::fs::File;
    let (out, where_from) = args.split_last().context("Expected a new save path")?;
    let resume = game.take.opening(true).map(|at| at.to_string());
    let start = where_from.first().map(String::as_str).or(resume.as_deref());
    let mut player = Player::new(game, play, start, smoke)?;
    player.take()?;
    player.ready = startup::prepare(game, device, true)?;
    let events = EventLoop::<Notice>::with_user_event().build()?;
    let mut file = File::create_new(out).context("Choose a fresh expedition save")?;
    let run = events.run_app(&mut player);
    let control = player
        .control
        .as_mut()
        .context("Expected a controlled seat")?;
    let left_at = player.tape.boundary();
    let mut report = control.save_live(&game.take, &mut player.tape, &mut file)?;
    run?;
    if let Some(error) = player.error {
        return Err(error);
    }
    if smoke {
        ensure!(player.frames == 6, "Play smoke test interrupted");
    }
    let view = player.view.as_mut().context("Window did not open")?;
    report["display"] = json!({"renderer":finish(&mut view.stage)?,"frames":player.frames,
        "occluded":player.occluded,"size":player.size,"camera":player.camera,
        "last_boundary":left_at,"smoke":smoke});
    Ok(report)
}

pub(crate) fn watch(
    game: &Session,
    play: Playback,
    start: Option<&String>,
    smoke: bool,
    device: Option<DeviceStart>,
) -> Result<Value> {
    let mut player = Player::new(game, play, start.map(String::as_str), smoke)?;
    player.ready = startup::prepare(game, device, true)?;
    EventLoop::<Notice>::with_user_event()
        .build()?
        .run_app(&mut player)?;
    if let Some(error) = player.error {
        return Err(error);
    }
    let view = player.view.as_mut().context("Window did not open")?;
    let renderer = finish(&mut view.stage)?;
    let end = player.tape.boundary();
    if smoke {
        ensure!(
            player.frames == 6 && end == player.last,
            "Playback smoke run interrupted"
        );
    }
    Ok(
        json!({"version":1,"mode":if smoke{"smoke"}else{"watch"},"take":game.take.identity(),
        "boundary":end,"frames":player.frames,"occluded":player.occluded,"size":player.size,
        "fps":if smoke{30}else{game.scene.fps},"camera":player.camera,
        "state":player.tape.trip.game().digest(),"renderer":renderer}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Book, Scene, Source, Take, Weather, scene};
    #[test]
    fn background_replay_decouples_the_clock_from_presentation() -> Result<()> {
        use KeyCode::*;
        use std::time::Duration;
        let game = Session::new(
            Take::expedition(&Source::Sample)?,
            Scene::read(include_bytes!("../../examples/trail.json"))?,
            Weather::read("calm")?,
        )?;
        let mut reference = game.playback(&game.take)?;
        for choice in 0..=2 {
            let mut p = Player::new(&game, game.playback(&game.take)?, None, false)?;
            for key in [F4, Tab, ArrowDown, ArrowDown] {
                p.menu.input(key, true);
            }
            for _ in 0..choice {
                p.menu.input(ArrowRight, true);
            }
            p.menu.input(F4, true);
            let run = choice != 0;
            assert!(!p.active);
            assert!(p.activity().present);
            assert_eq!(p.activity().simulate, run);
            assert_eq!(
                p.state().fps,
                Some(if choice == 2 {
                    game.scene.fps.min(15)
                } else {
                    game.scene.fps
                })
            );
            let now = Instant::now();
            // The first paint and a resize each need one frame while paused.
            if !run {
                for second in 0..2 {
                    let at = now + Duration::from_secs(second);
                    assert_eq!(p.wake(at), Wake::Draw);
                    p.pacer.began(at, p.state());
                    assert_eq!(p.wake(at + Duration::from_secs(1)), Wake::Idle);
                    p.pacer.invalidate();
                }
            }
            for second in 0..=2 {
                p.pacer.occluded = second == 2;
                assert_eq!(
                    p.background_step(now + Duration::from_secs(second))?
                        .is_some(),
                    run
                );
                assert_eq!(p.activity().present, !p.pacer.occluded);
                let at = p.first + if run { second as u32 * 60 } else { 0 };
                assert_eq!(p.tape.boundary(), at);
                reference.seek(&game.take, at)?;
                assert_eq!(p.tape.trip.save().trace, reference.trip.save().trace);
            }
            p.pacer.suspended = true;
            assert!(p.background_step(now + Duration::from_secs(3))?.is_none());
            p.pacer.suspended = false;
            p.pacer.occluded = false;
            p.active = true;
            p.release();
            assert!(p.background_step(now + Duration::from_secs(5))?.is_none());
            assert_eq!(p.clock.turns(now + Duration::from_secs(5), 60), 0);
            assert_eq!(p.state().fps, Some(game.scene.fps));
        }
        Ok(())
    }

    #[test]
    fn replay_observers_follow_each_new_tick_once() -> Result<()> {
        let take = Take::expedition(&Source::Sample)?;
        let mut playback = Playback::new(&take)?;
        let mut observed = vec![];
        for boundary in [3, 3, 7] {
            playback.seek_observed(&take, boundary, |p| observed.push(p.boundary()))?;
        }
        assert_eq!(observed, (1..=7).collect::<Vec<_>>());
        let trace = playback.trip.save().trace;
        playback.seek(&take, 2)?;
        playback.seek(&take, 7)?;
        assert_eq!(trace, playback.trip.save().trace);
        Ok(())
    }

    #[test]
    #[ignore = "requires fonts for all ten languages"]
    fn localized_hud_fonts() {
        Menu::check_hud_fonts(&[
            include_str!("../hud/strings.tsv"),
            include_str!("../hud/story.tsv"),
        ]);
    }

    #[test]
    #[ignore = "requires hardware D3D12 and fonts for all ten languages"]
    fn localized_dialogue_readback() -> Result<()> {
        use sha2::{Digest, Sha256};
        let mut scene = Scene::read(include_bytes!("../../examples/trail.json"))?;
        let captures = std::env::var_os("TAKTVALE_DIALOGUE_IMAGES");
        scene.size = [1920, 1080];
        let size = scene.size;
        let game = Session::new(
            Take::expedition(&Source::Sample)?,
            scene,
            Weather::read("calm")?,
        )?;
        let mut player = Player::new(&game, game.playback(&game.take)?, Some("hearth"), false)?;
        let state = player.tape.trip.game().digest();
        let image = game.prepare(&player.tape, player.camera, size)?;
        let mut stage = super::super::open(&game, Validation::Debug)?;
        let mut seen = std::collections::HashSet::new();
        for language in taktvale_windows::player::Language::ALL {
            let pages = player.menu.open_test_notes(language, size, 100);
            for page in 1..=pages {
                let overlay = player.menu.overlay(size);
                let mut draw = frame(&game.scene, player.tape.boundary(), &image);
                draw.overlay = &overlay;
                let screen = stage.capture_posed(&draw, layers(&image))?;
                assert!(seen.insert(Sha256::digest(&screen)), "{language:?} {page}");
                if let Some(dir) = &captures {
                    let file = format!("emberford-{}-{page}.png", language.tag());
                    super::super::save(&std::path::Path::new(dir).join(file), size, &screen)?;
                }
                assert!(player.menu.input(KeyCode::PageDown, true).is_none());
                assert_eq!(state, player.tape.trip.game().digest());
            }
            player.menu.close_test_notes();
        }
        println!("Captured {} dialogue pages", seen.len());
        finish(&mut stage)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires hardware D3D12 and fonts for all ten languages"]
    fn localized_hud_readback() -> Result<()> {
        use sha2::{Digest, Sha256};
        let mut scene = Scene::read(include_bytes!("../../examples/trail.json"))?;
        let capture = std::env::var_os("TAKTVALE_HUD_IMAGES");
        scene.size = [1920, 1080];
        let size = scene.size;
        let game = Session::new(
            Take::expedition(&Source::Sample)?,
            scene,
            Weather::read("calm")?,
        )?;
        let mut player = Player::new(&game, game.playback(&game.take)?, Some("hearth"), false)?;
        player.take()?;
        player.input(KeyCode::KeyG, true)?;
        let mut stage = super::super::open(&game, Validation::Debug)?;
        use taktvale_action::frontier::campaign::{Manifest, Progress, sample};
        let book = Manifest::read(sample::MANIFEST)
            .unwrap()
            .bind(sample::templates().unwrap())
            .unwrap();
        let report = crate::road::Road::new(Progress::new(&book)).report();
        let hearth = player.tape.boundary();
        // The guide approaches the waypoint at 1.5 and 1.0 metres after rounding.
        for (page, tick) in [
            ("depot", hearth),
            ("trail", hearth),
            ("tenths", hearth + 79),
            ("unit", hearth + 83),
            ("battle", 901),
        ] {
            player.advance(tick - player.tape.boundary())?;
            let state = player.tape.trip.game().digest();
            let image = if page == "depot" {
                road::backdrop(&game, &player.tape, size)?
            } else {
                game.prepare(&player.tape, player.camera, size)?
            };
            let mut seen = std::collections::HashSet::new();
            for language in taktvale_windows::player::Language::ALL {
                player.menu.hud_language(language);
                let draw_hud = |size, menu: &Menu| {
                    if page == "depot" {
                        hud::road::draw(size, &report, Some(menu))
                    } else {
                        hud::draw_bound(
                            &player.tape,
                            image.seat,
                            size,
                            false,
                            hud::Hints {
                                visible: true,
                                menu: Some(menu),
                            },
                            (
                                hud::Driver::Solo {
                                    guide: player.guide,
                                },
                                player.camera.azimuth,
                            ),
                        )
                    }
                };
                player.menu.test_text_size(130);
                let max = draw_hud([3840, 2160], &player.menu).data.len();
                assert!(max < 16 << 20, "{language:?} {page} bytes={max}");
                player.menu.test_text_size(100);
                let overlay = draw_hud(size, &player.menu);
                assert!(overlay.data.len() < 16 << 20, "{language:?} {page}");
                let mut draw = frame(&game.scene, player.tape.boundary(), &image);
                draw.overlay = &overlay.data;
                let screen = stage.capture_posed(&draw, layers(&image))?;
                assert!(seen.insert(Sha256::digest(&screen)), "{language:?} {page}");
                if let Some(dir) = &capture {
                    let file = format!("emberford-{}-{page}.png", language.tag());
                    super::super::save(&std::path::Path::new(dir).join(file), size, &screen)?;
                }
                assert_eq!(state, player.tape.trip.game().digest());
            }
        }
        finish(&mut stage)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires hardware D3D12"]
    fn player_settings_readback() -> Result<()> {
        use KeyCode::*;
        let mut scene = Scene::read(include_bytes!("../../examples/trail.json"))?;
        let capture = std::env::var_os("TAKTVALE_SETTINGS_IMAGES");
        scene.size = if capture.is_some() {
            [1920, 1080]
        } else {
            [1280, 720]
        };
        let game = Session::new(
            Take::expedition(&Source::Sample)?,
            scene,
            Weather::read("calm")?,
        )?;
        let mut player = Player::new(&game, game.playback(&game.take)?, Some("hearth"), false)?;
        let state = player.tape.trip.game().digest();
        for key in [F4, ArrowRight, ArrowDown, Enter, KeyI] {
            assert!(player.menu.input(key, true).is_none());
        }
        let size = game.scene.size;
        let overlay = player.menu.overlay(size);
        let image = game.prepare(&player.tape, player.camera, size)?;
        let mut stage = super::super::open(&game, Validation::Debug)?;
        let mut draw = frame(&game.scene, player.tape.boundary(), &image);
        let plain = stage.capture_posed(&draw, layers(&image))?;
        draw.overlay = &overlay;
        let pixels = stage.capture_posed(&draw, layers(&image))?;
        assert!(pixels.iter().zip(&plain).filter(|(a, b)| a != b).count() > 100_000);
        if let Some(dir) = capture {
            super::super::save(
                &std::path::Path::new(&dir).join("emberford.png"),
                size,
                &pixels,
            )?;
            for language in taktvale_windows::player::Language::ALL {
                let mut captures = Vec::new();
                for (page, options) in [("controls", false), ("options", true)] {
                    player.menu.preview(language, options);
                    let geometry = player.menu.overlay(size);
                    let mut draw = frame(&game.scene, player.tape.boundary(), &image);
                    draw.overlay = &geometry;
                    let screen = stage.capture_posed(&draw, layers(&image))?;
                    assert!(screen != plain && screen != pixels);
                    let file = format!("emberford-{}-{page}.png", language.tag());
                    super::super::save(&std::path::Path::new(&dir).join(file), size, &screen)?;
                    captures.push(screen);
                }
                assert!(captures[0] != captures[1]);
            }
        }
        finish(&mut stage)?;
        assert_eq!(state, player.tape.trip.game().digest());
        Ok(())
    }

    #[test]
    fn manual_travel_switches_seats_from_a_cut_and_guides_across_both_transitions() -> Result<()> {
        let game = Session::new(
            Take::expedition(&Source::Sample)?,
            Scene::read(include_bytes!("../../examples/trail.json"))?,
            Weather::read("calm")?,
        )?;
        let mut player = Player::new(&game, game.playback(&game.take)?, Some("hearth"), false)?;
        assert_eq!(player.camera.subject.unwrap().slot, 2);
        assert_eq!(game.followed_seat(&player.tape, player.camera), 2);
        player.take()?;
        assert!(player.camera.subject.is_none());
        player.input(KeyCode::KeyG, true)?;
        player.advance(901 - 495)?;
        assert_eq!(
            player.tape.trip.game().state().stage,
            taktvale_action::frontier::Stage::Encounter
        );
        player.advance(1358 - 901)?;
        assert_eq!(
            player.tape.trip.game().state().stage,
            taktvale_action::frontier::Stage::Return
        );
        assert!(!player.done());
        player.advance(1623 - 1358)?;
        assert_eq!(player.tape.trip.save().trace, {
            let mut recorded = game.playback(&game.take)?;
            recorded.seek(&game.take, 1623)?;
            recorded.trip.save().trace
        });
        player.input(KeyCode::KeyG, true)?;
        player.input(KeyCode::KeyE, true)?;
        player.input(KeyCode::KeyE, false)?;
        player.advance(10)?;
        assert!(player.done());
        let (r, _) = player
            .control
            .as_ref()
            .unwrap()
            .result(&game.take, &player.tape)?;
        assert_eq!(r["end"]["boundary"], 1624);
        assert_eq!(r["manual"]["inputs"], 1);
        assert_eq!(r["manual"]["interactions"]["delivered"], 1);
        Ok(())
    }

    #[test]
    fn both_gamepads_and_the_keyboard_record_the_same_light_attack() -> Result<()> {
        use taktvale_windows::player::pad::{Family, State};
        let game = Session {
            take: Take::load(&Source::Sample)?,
            scene: Scene::read(scene::DEFAULT.as_bytes())?,
            book: Book::new()?,
            weather: Weather::read("calm")?,
        };
        let attack = |pad| -> Result<_> {
            let mut p = Player::new(&game, game.playback(&game.take)?, Some("draw"), false)?;
            p.take()?;
            p.active = true;
            for held in [false, true, true, false] {
                if let Some(family) = pad {
                    let frame = match family {
                        Family::Xbox => State::xinput(if held { 0x200 } else { 0 }, [0; 2], [0; 4]),
                        Family::DualSense => State::dualsense(&[
                            1,
                            128,
                            128,
                            128,
                            128,
                            8,
                            u8::from(held) * 2,
                            0,
                            0,
                            0,
                        ])
                        .unwrap(),
                    };
                    for (key, down) in p
                        .menu
                        .process(Some(family), frame, Instant::now(), false)
                        .keys
                    {
                        p.input(key, down)?;
                    }
                } else if p.tape.boundary() == 948 && held {
                    p.input(KeyCode::KeyJ, true)?;
                } else if !held {
                    p.input(KeyCode::KeyJ, false)?;
                }
                if !p.paused {
                    p.advance(1)?;
                }
            }
            let save = p.tape.trip.save();
            assert_eq!(p.tape.boundary(), 951);
            assert_eq!(
                save.at(948).unwrap()[0].button,
                taktvale_action::frontier::Button::Light
            );
            Ok(save.trace)
        };
        let reference = attack(None)?;
        for family in [Family::Xbox, Family::DualSense] {
            assert_eq!(attack(Some(family))?, reference);
        }
        Ok(())
    }

    #[test]
    fn live_keys_keep_the_prefix_and_cannot_seek_over_new_commands() -> Result<()> {
        let game = Session {
            take: Take::load(&Source::Sample)?,
            scene: Scene::read(scene::DEFAULT.as_bytes())?,
            book: Book::new()?,
            weather: Weather::read("calm")?,
        };
        let mut player = Player::new(&game, game.playback(&game.take)?, Some("draw"), false)?;
        player.take()?;
        player.active = true;
        assert!(player.state().paused);
        player.input(KeyCode::KeyJ, true)?;
        assert!(!player.state().paused);
        player.advance(2)?;
        for key in [KeyCode::KeyR, KeyCode::ArrowLeft, KeyCode::Digit1] {
            player.input(key, true)?;
            assert_eq!(player.tape.boundary(), 950);
        }
        player.input(KeyCode::Tab, true)?;
        assert!(player.state().paused);
        player.input(KeyCode::Tab, true)?;
        player.advance(1)?;
        let save = player.tape.trip.save();
        assert_eq!(
            save.at(948).unwrap()[0].button,
            taktvale_action::frontier::Button::Light
        );
        assert_eq!(
            save.at(950).unwrap()[0],
            taktvale_action::frontier::Input::default()
        );
        let control = player.control.as_ref().unwrap();
        let (record, _) = control.result(&game.take, &player.tape)?;
        assert_eq!(record["manual"]["inputs"], 3);
        assert_eq!(record["end"]["stage"], "encounter");
        Ok(())
    }

    #[test]
    fn inspection_holds_still_and_only_advances_by_requested_steps() -> Result<()> {
        let game = Session {
            take: Take::load(&Source::Sample)?,
            scene: Scene::read(scene::DEFAULT.as_bytes())?,
            book: Book::new()?,
            weather: Weather::read("calm")?,
        };
        let mut player = Player::new(&game, game.playback(&game.take)?, Some("flare"), false)?;
        let now = Instant::now();
        player.active = true;
        player.pacer.began(now, player.state());
        let later = now + std::time::Duration::from_secs(1);
        assert_eq!(player.wake(later), Wake::Idle);
        player.key(KeyCode::ArrowLeft)?;
        assert_eq!(player.wake(later), Wake::Draw);
        assert_eq!(player.tape.boundary(), 964);
        player.key(KeyCode::ArrowRight)?;
        assert_eq!(player.tape.boundary(), 965);
        player.key(KeyCode::Digit1)?;
        assert_eq!(player.tape.boundary(), player.first);
        player.key(KeyCode::ArrowLeft)?;
        assert_eq!(player.tape.boundary(), player.first);
        player.key(KeyCode::Space)?;
        assert!(!player.state().paused);
        player.pacer.began(later, player.state());
        player.active = false;
        assert_eq!(
            player.wake(later + std::time::Duration::from_secs(1)),
            Wake::Idle
        );
        player.active = true;
        player.seek(player.last)?;
        player.key(KeyCode::Space)?;
        assert!(!player.state().paused);
        assert_eq!(player.tape.boundary(), player.first);
        Ok(())
    }
}
