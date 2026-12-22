use super::{finish, lighting, options, world};
use crate::{
    Launch, Mode, actors,
    controls::{Clock, Input},
    finish_session, hud,
    mesh::Mesh,
    pacing::{Pacer, Playback, Wake},
    report,
    scene::{Focus, Scene},
    session::Session,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use taktvale_action::crossing::Action;
use taktvale_d3d12::{
    Presentation,
    stage::{Frame, Stage},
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
    window: Arc<Window>,
    stage: Stage,
}

struct App<'a> {
    config: &'a Launch,
    game: Session<'a>,
    land: Mesh,
    scene: Scene,
    view: Option<View>,
    pacer: Pacer,
    active: bool,
    paused: bool,
    input: Input,
    clock: Clock,
    drag: bool,
    cursor: Option<[f64; 2]>,
    frames: u64,
    occluded: u64,
    error: Option<anyhow::Error>,
}

impl App<'_> {
    fn smoke(&self) -> bool {
        self.config.mode == Mode::Smoke
    }
    fn playback(&self) -> Playback {
        Playback {
            fps: Some(self.scene.fps),
            paused: !self.smoke() && (!self.active || self.paused || self.game.done()),
        }
    }
    fn wake(&self, now: Instant) -> Wake {
        // A visible background window still needs its first paint and resizes.
        // Losing focus pauses the clock without requesting another frame.
        let visible = self.smoke()
            || !self
                .view
                .as_ref()
                .is_some_and(|v| v.window.is_minimized() == Some(true));
        self.pacer.wake(now, visible, self.playback())
    }
    fn start(&mut self, event: &ActiveEventLoop) -> Result<()> {
        self.pacer.suspended = false;
        self.idle();
        if self.view.is_some() {
            return Ok(());
        }
        if self.smoke() {
            self.scene.size = [480, 270];
            self.scene.fps = 30;
        }
        let [w, h] = self.scene.size;
        let attributes = Window::default_attributes()
            .with_title("Taktvale   /   Timber Crossing")
            .with_inner_size(PhysicalSize::new(w, h))
            .with_min_inner_size(PhysicalSize::new(320, 180))
            .with_active(!self.smoke())
            .with_visible(!self.smoke());
        let window = Arc::new(event.create_window(attributes)?);
        let actual = window.inner_size();
        if !self.smoke() && actual.width > 0 && actual.height > 0 {
            self.scene.size = [actual.width, actual.height];
        }
        self.active = self.smoke() || window.has_focus();
        let stage = Stage::window_sampled(
            window.clone(),
            self.scene.size,
            world(&self.land, &self.scene),
            options(self.config),
            super::sampling(&self.scene),
        )?;
        self.view = Some(View { window, stage });
        Ok(())
    }
    fn idle(&mut self) {
        self.pacer.reset();
        self.release();
    }
    fn release(&mut self) {
        self.clock.reset();
        self.input.select(self.input.seat);
        self.drag = false;
        self.cursor = None;
    }
    fn step(&mut self) -> Result<()> {
        if !self.game.done() {
            self.game.step(self.input.next())?;
        }
        Ok(())
    }

    fn key(&mut self, key: KeyCode, down: bool, event: &ActiveEventLoop) -> Result<()> {
        use KeyCode::*;
        let action = match key {
            KeyW => Some(Action::North),
            KeyS => Some(Action::South),
            KeyA => Some(Action::West),
            KeyD => Some(Action::East),
            KeyF => Some(Action::Fell),
            KeyB => Some(Action::Build),
            KeyT if self.game.world.survival.is_some() => Some(Action::Tend),
            _ => None,
        };
        if let Some(a) = action {
            self.input.key(a, down);
            if down && self.paused && self.input.seat.is_some() {
                self.step()?;
                self.pacer.invalidate();
            }
            return Ok(());
        }
        if !down {
            return Ok(());
        }
        match key {
            Digit0 => self.input.select(None),
            Digit1 => self.input.select(Some(1)),
            Digit2 => self.input.select(Some(2)),
            Digit3 => self.input.select(Some(3)),
            Digit4 => self.input.select(Some(4)),
            Escape => event.exit(),
            Space => {
                self.paused = !self.paused;
                self.clock.reset();
            }
            KeyN => {
                self.paused = true;
                self.clock.reset();
                self.step()?;
            }
            KeyP => self.scene.path = !self.scene.path,
            KeyH => self.scene.overlay = !self.scene.overlay,
            KeyR => {
                self.game = Session::open(
                    &self.config.source,
                    self.config.start,
                    self.config.resume,
                    self.config.host,
                )?;
                self.input.select(self.config.seat);
                self.paused = true;
                self.clock = Clock::default();
            }
            Home => self.scene.camera = self.config.scene.camera,
            KeyV => {
                use Focus::*;
                self.scene.camera.focus = match self.scene.camera.focus {
                    Camp => Fox,
                    Fox => Shelter,
                    Shelter if self.game.world.survival.is_some() => Hearth,
                    Shelter | Hearth => Tree,
                    Tree => Seat1,
                    Seat1 => Seat2,
                    Seat2 => Seat3,
                    Seat3 => Seat4,
                    Seat4 => Camp,
                };
            }
            _ => return Ok(()),
        }
        self.pacer.invalidate();
        Ok(())
    }

    fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        if let Some(v) = &mut self.view {
            v.stage.resize(size)?;
        }
        self.pacer.zero_size = size.contains(&0);
        if !self.pacer.zero_size {
            self.scene.size = size;
        }
        self.idle();
        Ok(())
    }

    fn handle(&mut self, event: &ActiveEventLoop, message: WindowEvent) -> Result<()> {
        if self.smoke() {
            return Ok(());
        }
        match message {
            WindowEvent::CloseRequested => event.exit(),
            WindowEvent::Focused(active) => {
                self.active = active;
                if active {
                    self.idle();
                } else {
                    self.release();
                }
            }
            WindowEvent::Occluded(hidden) => {
                self.pacer.occluded = hidden;
                self.idle();
            }
            WindowEvent::Resized(s) => self.resize([s.width, s.height])?,
            WindowEvent::KeyboardInput {
                event: k,
                is_synthetic: false,
                ..
            } if self.active && !k.repeat => {
                if let PhysicalKey::Code(code) = k.physical_key {
                    self.key(code, k.state.is_pressed(), event)?;
                }
            }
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
                    let c = &mut self.scene.camera;
                    c.azimuth = (c.azimuth - (position.x - x) as f32 * 0.24).rem_euclid(360.);
                    c.elevation = (c.elevation + (position.y - y) as f32 * 0.18).clamp(12., 85.);
                    self.pacer.invalidate();
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.active => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, v) => v,
                    MouseScrollDelta::PixelDelta(v) => v.y as f32 / 72.,
                };
                let c = &mut self.scene.camera;
                c.distance = (c.distance * 0.89_f32.powf(d)).clamp(2., 110.);
                self.pacer.invalidate();
            }
            WindowEvent::RedrawRequested => self.draw(event)?,
            _ => {}
        }
        Ok(())
    }

    fn smoke_resize(&mut self) -> Result<()> {
        let size = match self.frames {
            3 => [513, 297],
            6 => [480, 270],
            _ => return Ok(()),
        };
        let view = self.view.as_mut().context("Missing stage")?;
        if self.frames == 6 {
            view.stage.resize([0, 0])?;
            let status = view.stage.present(&Frame {
                light: lighting(&self.game, &self.scene),
                actors: &[],
                overlay: &[],
            })?;
            ensure!(
                status == Presentation::Suspended,
                "Expected zero-size suspension"
            );
        }
        let _ = view
            .window
            .request_inner_size(PhysicalSize::new(size[0], size[1]));
        view.stage.resize(size)?;
        self.scene.size = size;
        Ok(())
    }

    fn draw(&mut self, event: &ActiveEventLoop) -> Result<()> {
        let now = Instant::now();
        let playback = self.playback();
        if self.wake(now) != Wake::Draw {
            return Ok(());
        }
        self.pacer.began(now, playback);
        if self.smoke() {
            self.smoke_resize()?;
            self.step()?;
        } else if !playback.paused {
            for _ in 0..self.clock.turns(now, self.scene.turns_per_second) {
                self.step()?;
            }
        }
        let actors = actors::draw(&self.game, self.input.seat, self.scene.path);
        let overlay = hud::draw(&self.game, &self.scene, self.input.seat, playback.paused);
        let status = self
            .view
            .as_mut()
            .context("Missing stage")?
            .stage
            .present(&Frame {
                light: lighting(&self.game, &self.scene),
                actors: &actors.data,
                overlay: &overlay.data,
            })?;
        match status {
            Presentation::Submitted => {}
            Presentation::Occluded => self.occluded += 1,
            Presentation::Suspended => anyhow::bail!("Visible stage suspended"),
        }
        self.frames += 1;
        if self.smoke() && self.frames == 10 {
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
                Wake::Draw if self.smoke() => {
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

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if let Err(e) = self.start(event) {
            self.stop(event, e);
        }
    }
    fn suspended(&mut self, event: &ActiveEventLoop) {
        self.pacer.suspended = true;
        self.idle();
        event.set_control_flow(ControlFlow::Wait);
    }
    fn window_event(&mut self, event: &ActiveEventLoop, _: WindowId, message: WindowEvent) {
        let redraw = matches!(message, WindowEvent::RedrawRequested);
        if let Err(e) = self
            .handle(event, message)
            .and_then(|_| if redraw { self.schedule(event) } else { Ok(()) })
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

fn create<'a>(config: &'a Launch, game: Session<'a>, land: Mesh) -> App<'a> {
    let mut input = Input::default();
    input.select(config.seat);
    App {
        config,
        game,
        land,
        scene: config.scene,
        view: None,
        pacer: Pacer::default(),
        active: true,
        paused: true,
        input,
        clock: Clock::default(),
        drag: false,
        cursor: None,
        frames: 0,
        occluded: 0,
        error: None,
    }
}

pub(super) fn play<'a>(config: &'a Launch, game: Session<'a>, land: Mesh) -> Result<Value> {
    let mut app = create(config, game, land);
    let session = (|| {
        EventLoop::new()?.run_app(&mut app)?;
        if let Some(e) = app.error.take() {
            return Err(e);
        }
        ensure!(!app.smoke() || app.frames == 10, "Incomplete smoke check");
        let actors = actors::draw(&app.game, app.input.seat, app.scene.path);
        let mut result = report(&app.game, &app.scene, &app.land, &actors)?;
        result["graphics"] = finish(
            &mut app.view.as_mut().context("Missing display")?.stage,
            config,
        )?;
        result["display"] = json!({"frames":app.frames,"occluded":app.occluded,
            "fps_cap":app.scene.fps,"seat":app.input.seat,"camera":app.scene.camera});
        Ok(result)
    })();
    finish_session(config, &app.game, session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn inactive_windows_paint_once_on_open_and_resize() -> Result<()> {
        let config = Launch::parse(&["play".to_owned()])?;
        let game = Session::open(&config.source, 0, false, config.host)?;
        let mut app = create(&config, game, Mesh::default());
        app.paused = false;
        app.active = false;
        let now = Instant::now();
        assert!(app.playback().paused);
        assert_eq!(app.wake(now), Wake::Draw);
        app.pacer.began(now, app.playback());
        let later = now + Duration::from_secs(10);
        assert_eq!(app.wake(later), Wake::Idle);
        app.resize([0, 0])?;
        assert_eq!(app.wake(later), Wake::Idle);
        app.resize([640, 360])?;
        assert_eq!(app.wake(later), Wake::Draw);
        app.pacer.began(later, app.playback());
        assert_eq!(app.wake(later + Duration::from_secs(1)), Wake::Idle);
        app.active = true;
        app.idle();
        assert!(!app.playback().paused);
        assert_eq!(app.wake(later), Wake::Draw);
        Ok(())
    }
}
