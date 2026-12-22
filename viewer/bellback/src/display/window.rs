//! Play the expedition journal without advancing on paint events.
use super::{Playback, Session, attach, finish, frame, ground, pose, sample, world};
use crate::{
    Camera, Mode,
    pacing::{self, Pacer, Wake},
    ticks::Clock,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use taktvale_d3d12::{Options, Presentation, Validation, stage::Stage};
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

struct Player<'a> {
    session: &'a Session,
    tape: Playback,
    first: u32,
    last: u32,
    camera: Camera,
    paused: bool,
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
    view: Option<View>,
    error: Option<anyhow::Error>,
}

impl<'a> Player<'a> {
    fn new(
        session: &'a Session,
        mut tape: Playback,
        start: Option<&str>,
        smoke: bool,
    ) -> Result<Self> {
        let first = session
            .take
            .marks
            .entry
            .context("The expedition has no encounter")?;
        let last = session.take.marks.last.context("No last boundary")?;
        let (at, camera) = match start {
            Some(id) => session.camera(id)?,
            None => (first, session.scene.camera),
        };
        tape.seek(&session.take, at)?;
        Ok(Self {
            session,
            tape,
            first,
            last,
            camera,
            paused: start.is_some(),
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
            view: None,
            error: None,
        })
    }

    fn state(&self) -> pacing::Playback {
        pacing::Playback {
            fps: Some(if self.smoke {
                30
            } else {
                self.session.scene.fps
            }),
            paused: !self.smoke
                && (!self.active || self.paused || self.tape.boundary() == self.last),
        }
    }

    fn wake(&self, now: Instant) -> Wake {
        let visible = self.smoke
            || !self
                .view
                .as_ref()
                .is_some_and(|v| v.window.is_minimized() == Some(true));
        self.pacer.wake(now, visible, self.state())
    }

    fn release(&mut self) {
        self.clock.reset();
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
                self.camera = shot.camera;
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
        let actual = window.inner_size();
        if !self.smoke && actual.width > 0 && actual.height > 0 {
            self.size = [actual.width, actual.height];
        }
        self.active = self.smoke || window.has_focus();
        let scene = &self.session.scene;
        let validation = if self.smoke {
            Validation::Debug
        } else {
            Validation::Off
        };
        let stage = Stage::window_sampled(
            window.clone(),
            self.size,
            world(&ground(), scene),
            Options {
                validation,
                ..Options::default()
            },
            sample(scene),
        )?;
        self.view = Some(View {
            stage: attach(self.session, stage)?,
            window,
        });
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
            } if self.active && k.state.is_pressed() && !k.repeat => match k.physical_key {
                PhysicalKey::Code(KeyCode::Escape) => event.exit(),
                PhysicalKey::Code(key) => self.key(key)?,
                _ => {}
            },
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if self.active => {
                self.drag = state == ElementState::Pressed;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some([x, y]) = self.cursor.replace([position.x, position.y])
                    && self.drag
                {
                    let c = &mut self.camera;
                    c.azimuth = (c.azimuth - (position.x - x) as f32 * 0.24).rem_euclid(360.);
                    c.elevation = (c.elevation + (position.y - y) as f32 * 0.18).clamp(0., 85.);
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
        match self.frames {
            1 => self.seek(self.session.take.marks.contact.unwrap_or(self.last))?,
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
        if self.smoke {
            self.smoke_step()?;
        } else if !state.paused {
            let steps = self.clock.turns(now, 60);
            let t = (self.tape.boundary() + steps).min(self.last);
            self.tape.seek(&self.session.take, t)?;
        }
        self.pacer.began(now, state);
        let mode = if self.zones {
            Mode::Contact
        } else {
            Mode::Colour
        };
        let image = self
            .session
            .build(&self.tape, self.camera, self.size, mode, self.marks)?;
        let t = self.tape.boundary();
        let view = self.view.as_mut().context("Missing window")?;
        let draw = frame(&self.session.scene, t, &image);
        let status = if self.zones {
            view.stage.present(&draw)?
        } else {
            view.stage.present_posed(&draw, pose(&image))?
        };
        match status {
            Presentation::Submitted => {}
            Presentation::Occluded => self.occluded += 1,
            Presentation::Suspended => anyhow::bail!("Visible stage suspended"),
        }
        if !self.smoke {
            let hp = self.tape.trip.game().hunt().state().boss.hp;
            let title = if self.zones { "Zones" } else { "Bellback" };
            let status = if t == self.last {
                "End"
            } else if self.paused {
                "Paused"
            } else {
                "Watch"
            };
            view.window.set_title(&format!("Taktvale  /  {title}   ·   {status} {t} / {}   ·   {hp} HP   ·   Space pause   ← → step   1–9 shots   F3 contacts   V markers   R replay",self.last));
        }
        self.frames += 1;
        if self.smoke && self.frames == 6 {
            event.exit();
        }
        Ok(())
    }
    fn schedule(&mut self, event: &ActiveEventLoop) -> Result<()> {
        if self.view.is_none() || event.exiting() {
            return Ok(());
        }
        loop {
            let wake = self.wake(Instant::now());
            event.set_control_flow(match wake {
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
            });
            return Ok(());
        }
    }

    fn stop(&mut self, event: &ActiveEventLoop, e: anyhow::Error) {
        self.error.get_or_insert(e);
        event.exit();
    }
}

impl ApplicationHandler for Player<'_> {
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
        if let Err(e) = self.schedule(event) {
            self.stop(event, e);
        }
    }
}

pub(crate) fn watch(
    game: &Session,
    play: Playback,
    start: Option<&String>,
    smoke: bool,
) -> Result<Value> {
    let mut player = Player::new(game, play, start.map(String::as_str), smoke)?;
    EventLoop::new()?.run_app(&mut player)?;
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
    fn inspection_holds_still_and_only_advances_by_requested_steps() -> Result<()> {
        let game = Session {
            take: Take::load(&Source::Sample)?,
            scene: Scene::read(scene::DEFAULT.as_bytes())?,
            book: Book::new()?,
            weather: Weather::read("calm")?,
        };
        let mut player = Player::new(&game, Playback::new(&game.take)?, Some("flare"), false)?;
        let now = Instant::now();
        player.active = true;
        player.pacer.began(now, player.state());
        let later = now + std::time::Duration::from_secs(1);
        assert_eq!(player.wake(later), Wake::Idle);
        player.key(KeyCode::ArrowLeft)?;
        assert_eq!(player.wake(later), Wake::Draw);
        assert_eq!(player.tape.boundary(), 963);
        player.key(KeyCode::ArrowRight)?;
        assert_eq!(player.tape.boundary(), 964);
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
