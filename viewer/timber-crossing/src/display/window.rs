use super::{finish, lighting};
use crate::{
    Launch, Mode,
    controls::{Clock, Input},
    finish_session, finish_take, hud,
    mesh::Mesh,
    pacing::{Pacer, Playback, Wake},
    party::{
        Endpoint,
        worker::{self, Controls, Notice, Outcome},
    },
    report,
    scene::{Focus, Scene},
    session::Session,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{Arc, atomic::Ordering, mpsc},
    thread,
    time::Instant,
};
use taktvale_action::crossing::Action;
use taktvale_d3d12::{
    Presentation,
    stage::{DeviceRequest, Frame, Stage},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

struct View {
    window: Arc<Window>,
    stage: Stage,
}

struct EndSignal {
    wake: EventLoopProxy<Notice>,
    success: bool,
}
impl Drop for EndSignal {
    fn drop(&mut self) {
        let _ = self.wake.send_event(Notice::Stopped(self.success));
    }
}

struct Online {
    controls: Arc<Controls>,
    signal: Option<mpsc::Sender<()>>,
    badge: hud::PartyBadge,
    ended: bool,
}
struct App<'a> {
    online: Option<Online>,
    config: &'a Launch,
    game: Session<'a>,
    land: Mesh,
    scene: Scene,
    view: Option<View>,
    opening: Option<DeviceRequest>,
    pacer: Pacer,
    active: bool,
    paused: bool,
    input: Input,
    clock: Clock,
    blending: bool,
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
    fn background_fps(&self) -> Option<u16> {
        self.config.party.as_ref().and_then(|p| p.background_fps)
    }
    fn playback(&self) -> Playback {
        let fps = if self.active {
            self.scene.fps
        } else {
            self.scene
                .fps
                .min(self.background_fps().unwrap_or(self.scene.fps))
        };
        Playback {
            fps: Some(fps),
            // Party updates explicitly invalidate the view. Do not draw at
            // the FPS cap while waiting for a seat or the next accepted row.
            paused: self.online.is_some()
                || (!self.smoke()
                    && (!self.active || self.paused || (self.game.done() && !self.blending))),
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
            .with_title(format!("Taktvale   /   {}", self.scene.title.as_str()))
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
        let (stage, _) = super::open(
            self.config,
            &self.scene,
            &self.land,
            Some(window.clone()),
            self.opening.take(),
        )?;
        self.view = Some(View { window, stage });
        if let Some(online) = &mut self.online
            && let Some(signal) = online.signal.take()
        {
            signal
                .send(())
                .context("Party worker stopped before launch")?;
        }
        Ok(())
    }
    fn idle(&mut self) {
        self.pacer.reset();
        self.release();
    }
    fn release(&mut self) {
        if let Some(online) = &self.online {
            online.controls.release();
        }
        self.clock.reset();
        self.blending = false;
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
            KeyG if self.game.world.hauling.is_some() => Some(Action::Haul),
            _ => None,
        };
        if let Some(online) = &mut self.online {
            if let Some(a) = action {
                if !online.badge.waiting && !self.game.done() {
                    online.controls.key(a, down);
                }
                return Ok(());
            }
            match key {
                Space if down => {
                    online.badge.guide = online.controls.toggle();
                    self.pacer.invalidate();
                    return Ok(());
                }
                Digit0 | Digit1 | Digit2 | Digit3 | Digit4 | Space | KeyN | KeyR => return Ok(()),
                _ => {}
            }
        }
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
                self.blending = false;
                self.clock.reset();
            }
            KeyN => {
                self.paused = true;
                self.blending = false;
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
                self.blending = false;
            }
            Home => self.scene.camera = self.config.scene.camera,
            KeyV => {
                use Focus::*;
                self.scene.camera.focus = match self.scene.camera.focus {
                    Camp => Fox,
                    Fox => Shelter,
                    Shelter if self.game.world.survival.is_some() => Hearth,
                    Shelter | Hearth if self.game.world.hauling.is_some() => Depot,
                    Shelter | Hearth | Depot => Tree,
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

    fn frame_time(&mut self, now: Instant, playback: Playback) -> Result<f32> {
        if self.smoke() && self.online.is_none() {
            self.smoke_resize()?;
            self.step()?;
            return Ok(1.);
        }
        if playback.paused {
            return Ok(1.);
        }
        let rate = self.scene.turns_per_second;
        let smooth = self.scene.fps > rate;
        let (steps, fraction) = if smooth {
            self.clock.advance(now, rate)
        } else {
            (self.clock.turns(now, rate), 1.)
        };
        for _ in 0..steps {
            // Drain the last interval before idling, even when the take
            // contains only one turn. Never advance past its final row.
            if self.game.done() {
                self.blending = false;
                break;
            }
            self.step()?;
            self.blending = smooth;
        }
        Ok(if self.blending { fraction } else { 1. })
    }

    fn draw(&mut self, event: &ActiveEventLoop) -> Result<()> {
        let now = Instant::now();
        let playback = self.playback();
        if self.wake(now) != Wake::Draw {
            return Ok(());
        }
        self.pacer.began(now, playback);
        let blend = self.frame_time(now, playback)?;
        let picture = self.game.picture(blend);
        let actors = self
            .config
            .cast_at(&self.game, &self.scene, self.input.seat, &picture)?;
        let overlay = hud::with_party(
            &self.game,
            &self.scene,
            self.input.seat,
            playback.paused,
            self.online.as_ref().map(|peer| peer.badge),
        );
        let status = self
            .view
            .as_mut()
            .context("Missing stage")?
            .stage
            .present_posed(
                &Frame {
                    light: super::lighting_at(&self.game, &self.scene, &picture),
                    actors: &actors.data,
                    overlay: &overlay.data,
                },
                actors.skin(),
            )?;
        match status {
            Presentation::Submitted => {}
            Presentation::Occluded => self.occluded += 1,
            Presentation::Suspended => anyhow::bail!("Visible stage suspended"),
        }
        self.frames += 1;
        if self.smoke() && self.online.as_ref().map_or(self.frames == 10, |p| p.ended) {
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

impl ApplicationHandler<Notice> for App<'_> {
    fn user_event(&mut self, event: &ActiveEventLoop, notice: Notice) {
        if event.exiting() {
            return;
        }
        let Some(peer) = &mut self.online else { return };
        match notice {
            Notice::Listening(port) => {
                peer.badge.port = port;
                if let Some(view) = &self.view {
                    view.window.set_title(&format!(
                        "Taktvale   /   {}   /   Host {port}",
                        self.scene.title.as_str()
                    ));
                }
            }
            Notice::Connected(end) => {
                self.game.end = end;
                peer.badge.waiting = false;
            }
            Notice::Accepted(tick, row) => {
                if tick != self.game.tick() {
                    self.stop(event, anyhow::anyhow!("Party turn out of order"));
                    return;
                }
                if let Err(e) = self.game.apply(row) {
                    self.stop(event, e);
                    return;
                }
            }
            Notice::Stopped(ok) => {
                peer.ended = true;
                if !ok {
                    event.exit();
                    return;
                }
            }
        }
        if self.active
            || self.smoke()
            || self.background_fps().is_some()
            || !matches!(notice, Notice::Accepted(..))
        {
            self.pacer.invalidate();
        }
    }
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
        // On Windows winit can still enter the wait after this callback.
        // No more peer messages arrive after the final hidden frame.
        if event.exiting() {
            event.set_control_flow(ControlFlow::Poll);
        }
    }
}

fn create<'a>(config: &'a Launch, game: Session<'a>, land: Mesh) -> App<'a> {
    let mut input = Input::default();
    input.select(config.seat);
    App {
        online: config.party.as_ref().map(|room| {
            let (host, port) = match room.endpoint {
                Endpoint::Host { port, .. } => (true, port),
                Endpoint::Join { port, .. } => (false, port),
            };
            Online {
                controls: Arc::new(Controls::new(room)),
                signal: None,
                ended: false,
                badge: hud::PartyBadge {
                    host,
                    port,
                    waiting: true,
                    guide: room.guide,
                },
            }
        }),
        config,
        game,
        land,
        scene: config.scene,
        view: None,
        opening: None,
        pacer: Pacer::default(),
        active: true,
        paused: true,
        input,
        clock: Clock::default(),
        blending: false,
        drag: false,
        cursor: None,
        frames: 0,
        occluded: 0,
        error: None,
    }
}

fn drive<'a>(config: &'a Launch, app: &mut App<'a>, completed: &mut Option<Outcome>) -> Result<()> {
    let events = EventLoop::<Notice>::with_user_event().build()?;
    if let Some(room) = &config.party {
        let online = app.online.as_mut().context("Missing party controls")?;
        let (signal, start) = mpsc::channel();
        online.signal = Some(signal);
        let controls = online.controls.clone();
        let wake = events.create_proxy();
        thread::scope(|scope| -> Result<()> {
            let input = controls.clone();
            let task = scope.spawn(move || {
                // Publish the listening port only after the window and GPU
                // are ready, so their startup cannot exhaust a turn deadline.
                let mut end = EndSignal {
                    wake,
                    success: false,
                };
                start.recv().context("Party display could not start")?;
                let result = worker::run(config, room, &input, |note| {
                    let _ = end.wake.send_event(note);
                });
                end.success = result.as_ref().is_ok_and(|run| run.status.is_ok());
                result
            });
            // Unblock a worker waiting for startup even if the display
            // unwinds before it can signal. Never reuse a panicked event loop.
            let status = catch_unwind(AssertUnwindSafe(|| events.run_app(app)));
            if let Some(p) = &mut app.online {
                p.signal.take();
            }
            controls.cancel.store(true, Ordering::Relaxed);
            task.thread().unpark();
            let worker = task.join();
            let status = status.unwrap_or_else(|payload| resume_unwind(payload));
            let ended = worker.map_err(|_| anyhow::anyhow!("Party worker stopped unexpectedly"))?;
            match ended {
                Ok(outcome) => *completed = Some(outcome),
                Err(e) if app.error.is_none() => return Err(e),
                Err(_) => {}
            }
            status?;
            Ok(())
        })?;
    } else {
        events.run_app(app)?;
    }
    if let Some(e) = app.error.take() {
        return Err(e);
    }
    if app.smoke() {
        if app.online.is_some() {
            ensure!(app.frames > 0, "No party frame was submitted");
        } else {
            ensure!(app.frames == 10, "Incomplete smoke check");
        }
    }
    Ok(())
}

fn final_report(app: &mut App<'_>) -> Result<Value> {
    let actors = app.config.cast(&app.game, &app.scene, app.input.seat)?;
    let mut result = report(&app.game, &app.scene, &app.land, &actors)?;
    result["graphics"] = finish(
        &mut app.view.as_mut().context("Missing display")?.stage,
        app.config,
    )?;
    result["display"] = json!({"frames":app.frames,"occluded":app.occluded,
        "fps_cap":app.scene.fps,"seat":app.input.seat,"camera":app.scene.camera});
    Ok(result)
}

pub(super) fn play<'a>(
    config: &'a Launch,
    game: Session<'a>,
    land: Mesh,
    device: Option<DeviceRequest>,
) -> Result<Value> {
    let mut app = create(config, game, land);
    app.opening = device;
    let mut completed = None;
    let status = drive(config, &mut app, &mut completed);
    let Some(Outcome {
        status: network,
        report: party,
        take,
    }) = completed
    else {
        let session = status.and_then(|_| final_report(&mut app));
        return finish_session(config, &app.game, session);
    };
    let count = take["inputs"]
        .as_array()
        .context("Missing completed input history")?
        .len() as u32;
    let result = (|| {
        status?;
        network?;
        // Closing a window can race the last posted input. The worker owns
        // the accepted row, including a host turn whose receipt was lost.
        app.game.end = party["end"].as_u64().context("Missing party stop tick")? as u32;
        for i in app.game.tick()..count {
            let row = serde_json::from_value(take["inputs"][i as usize].clone())?;
            app.game.apply(row)?;
        }
        let mut result = final_report(&mut app)?;
        ensure!(
            result["session"]["replay"] == party["replay"],
            "Display diverged from the party"
        );
        result["party"] = party;
        Ok(result)
    })();
    if let Some(path) = &config.save {
        finish_take(path, count, Ok(take), result)
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn local_play_samples_the_last_interval_before_idling() -> Result<()> {
        let config = Launch::parse(&["play".to_owned(), "--cedar".to_owned()])?;
        let last = config.source.limit();
        let now = Instant::now();
        for fps in [4, 8, 30] {
            let game = Session::open(&config.source, last - 1, false, config.host)?;
            let mut app = create(&config, game, Mesh::default());
            app.scene.fps = fps;
            app.scene.turns_per_second = 8;
            app.paused = false;
            assert_eq!(app.frame_time(now, app.playback())?, 1.);
            let sample = app.frame_time(now + Duration::from_micros(187_500), app.playback())?;
            assert_eq!(app.game.tick(), last);
            if fps > 8 {
                assert_eq!(sample, 0.5);
                assert_eq!(app.game.picture(sample).tick, last - 1);
                assert!(!app.playback().paused);
            } else {
                assert_eq!(sample, 1.);
                assert!(app.playback().paused);
            }
            assert_eq!(
                app.frame_time(now + Duration::from_millis(250), app.playback())?,
                1.
            );
            assert!(app.playback().paused);
            assert_eq!(app.game.tick(), last);
        }
        Ok(())
    }

    #[test]
    fn losing_focus_cannot_replay_the_interval_before_the_pause() -> Result<()> {
        let config = Launch::parse(&["play".to_owned(), "--cedar".to_owned()])?;
        let game = Session::open(&config.source, 30, false, config.host)?;
        let mut app = create(&config, game, Mesh::default());
        app.paused = false;
        app.scene.fps = 30;
        app.scene.turns_per_second = 8;
        let t = Instant::now();
        assert_eq!(app.frame_time(t, app.playback())?, 1.);
        assert_eq!(
            app.frame_time(t + Duration::from_micros(187_500), app.playback())?,
            0.5
        );
        assert_eq!(app.game.tick(), 31);
        app.active = false;
        app.idle();
        assert_eq!(
            app.frame_time(t + Duration::from_secs(1), app.playback())?,
            1.
        );
        app.active = true;
        let resume = t + Duration::from_secs(4);
        assert_eq!(app.frame_time(resume, app.playback())?, 1.);
        assert_eq!(
            app.frame_time(resume + Duration::from_millis(30), app.playback())?,
            1.
        );
        assert_eq!(app.game.tick(), 31);
        assert_eq!(
            app.frame_time(resume + Duration::from_micros(62_500), app.playback())?,
            0.
        );
        assert_eq!(app.game.tick(), 32);
        Ok(())
    }

    #[test]
    fn a_party_only_repaints_when_its_view_changes() -> Result<()> {
        let config = Launch::parse(&[
            "join".to_owned(),
            "3616".to_owned(),
            "4".to_owned(),
            "--hearth".to_owned(),
        ])?;
        let game = Session::open(&config.source, 0, false, config.host)?;
        let mut app = create(&config, game, Mesh::default());
        let now = Instant::now();
        app.pacer.began(now, app.playback());
        let later = now + Duration::from_secs(1);
        assert_eq!(app.wake(later), Wake::Idle);
        app.pacer.invalidate();
        assert_eq!(app.wake(later), Wake::Draw);
        app.pacer.began(later, app.playback());
        app.active = false;
        app.release();
        assert_eq!(app.wake(later + Duration::from_secs(1)), Wake::Idle);
        assert_eq!(app.input.seat, Some(4));
        Ok(())
    }

    #[test]
    fn a_second_view_caps_dirty_paints_and_idles_between_inputs() -> Result<()> {
        let args = "host 0 2 --background-fps 5"
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let config = Launch::parse(&args)?;
        let game = Session::open(&config.source, 0, false, config.host)?;
        let mut app = create(&config, game, Mesh::default());
        let now = Instant::now();
        app.active = false;
        assert_eq!(app.playback().fps, Some(5));
        app.pacer.began(now, app.playback());
        assert_eq!(app.wake(now + Duration::from_secs(1)), Wake::Idle);
        app.pacer.invalidate();
        assert_eq!(
            app.wake(now + Duration::from_millis(33)),
            Wake::At(now + Duration::from_millis(200))
        );
        app.pacer.occluded = true;
        assert_eq!(app.wake(now + Duration::from_secs(2)), Wake::Idle);
        app.pacer.occluded = false;
        app.active = true;
        assert_eq!(app.playback().fps, Some(30));
        Ok(())
    }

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
