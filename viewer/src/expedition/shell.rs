#[path = "shell/pacing.rs"]
mod pacing;
#[cfg(fir_creek_standalone)]
type DefaultDevice = crate::creek::Client;
#[cfg(not(fir_creek_standalone))]
type DefaultDevice = Gpu;
#[cfg(not(fir_creek_standalone))]
use crate::gpu::Gpu;
use crate::{
    Controls,
    math::{Camera, View},
    mesh::Mesh,
};
use anyhow::{Result, bail, ensure};
pub(crate) use pacing::Playback;
use pacing::{Pacer, Wake};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize, Size},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode as Key, PhysicalKey},
    window::{Window, WindowId},
};

#[cfg(alder_standalone)]
impl Playback {
    fn for_window(self, activity: taktvale_windows::player::Activity) -> Self {
        Self {
            paused: self.paused || !activity.simulate,
            fps: activity.fps,
        }
    }
}

pub trait Screen<D = DefaultDevice> {
    fn title(&self) -> &'static str;
    fn controls(&mut self) -> &mut Controls;
    fn camera(&mut self) -> &mut Camera;
    fn geometry(&self) -> &Mesh;
    fn open_device(&mut self, window: Arc<Window>) -> Result<D>
    where
        D: DisplayDevice,
    {
        D::open(window, self.geometry())
    }
    #[cfg(alder_standalone)]
    fn translate(&mut self, key: Key, pressed: bool) -> Option<Key>;
    #[cfg(alder_standalone)]
    fn settings_open(&self) -> bool;
    #[cfg(alder_standalone)]
    fn menu(&mut self) -> &mut crate::player_services::Menu;
    #[cfg(alder_standalone)]
    fn service_due(&self) -> bool;
    fn button(&mut self, key: Key) -> Result<()>;
    fn update(&mut self, elapsed: Duration) -> Result<()>;
    fn present(&self, gpu: &D) -> Result<bool>;
    fn tick(&self) -> u32;
    fn finish(&mut self, _gpu: &D) -> Result<()> {
        Ok(())
    }
    fn playback(&self) -> Option<Playback> {
        None
    }
    fn borderless(&self) -> bool {
        false
    }
    fn display_changed(&mut self, _window: &Window) {}
    fn window_pixels(&self) -> Option<[u32; 2]> {
        None
    }
    fn start_light(&self) -> Option<u8> {
        None
    }
    fn hidden(&self) -> bool {
        false
    }
    fn background(&self) -> bool {
        false
    }
    fn finished_run(&self) -> bool {
        false
    }
    fn blur(&mut self) {
        *self.controls() = Controls::empty();
    }
    fn drag(&mut self, x: f32, y: f32) {
        self.camera().orbit(x, y)
    }
    fn primary(&mut self, _pressed: bool) {}
}

pub(crate) trait DisplayDevice: Sized {
    fn open(window: Arc<Window>, mesh: &Mesh) -> Result<Self>;
    fn resize(&mut self, width: u32, height: u32) -> Result<()>;
    fn set_light(&mut self, light: u8);
    fn cycle_light(&mut self, indirect: bool) -> String;
    fn cycle_levels(&mut self) -> String;
    fn cycle_reflections(&mut self) -> String;
    fn cycle_post(&mut self) -> String;
    fn cycle_bounces(&mut self) -> String;
    fn smoke_report(&self, frames: u32, ticks: u32) -> serde_json::Value {
        serde_json::json!({"presented":frames,"ticks":ticks})
    }
}

struct App<G, D> {
    game: G,
    // Keep the window alive while the renderer releases its presentation resources.
    gpu: Option<D>,
    window: Option<Arc<Window>>,
    last: Instant,
    smoke: bool,
    frames: u32,
    active: bool,
    pacer: Pacer,
    #[cfg(alder_standalone)]
    caption: Option<(taktvale_windows::player::Language, &'static str)>,
    error: Option<anyhow::Error>,
}

impl<G: Screen<D>, D: DisplayDevice> App<G, D> {
    fn schedule(&mut self, event: &ActiveEventLoop) -> Result<()> {
        use winit::event_loop::ControlFlow;
        if event.exiting() || self.smoke || self.game.hidden() {
            return Ok(());
        }
        let Some(w) = &self.window else {
            return Ok(());
        };
        let now = Instant::now();
        #[cfg(alder_standalone)]
        {
            let g = &mut self.game;
            if self.pacer.available(self.active) {
                let update = g.menu().poll(now, false);
                if update.clear {
                    g.blur();
                }
                if update.redraw {
                    self.pacer.invalidate();
                }
                for (key, down) in update.keys {
                    if !down {
                        g.controls().keys.remove(&key);
                    } else if g.controls().keys.insert(key) {
                        let before = g.playback();
                        g.button(key)?;
                        if before.map(|s| s.paused) != g.playback().map(|s| s.paused) {
                            self.last = now;
                        }
                        self.pacer.invalidate();
                    }
                }
                let [x, y] = update.look;
                if update.look != [0.; 2] && g.camera().view != View::Fixed {
                    g.drag(-x * 2.6, -y * 1.8);
                    self.pacer.invalidate();
                }
                if update.zoom != 0. {
                    let cam = g.camera();
                    cam.radius = (cam.radius - update.zoom * 0.55).clamp(2.8, 17.);
                    self.pacer.invalidate();
                }
            }
            if g.menu().exiting() {
                event.exit();
                return Ok(());
            }
            g.menu().display(w);
            let language = g.menu().language();
            let key = g.menu().legend().choose("F4", "MENU", "OPTIONS");
            if self.caption != Some((language, key)) {
                use crate::game_text::Message;
                let hint = Message::prompt(key, &Message::Settings).render(language.tag());
                w.set_title(&format!("{}  |  {hint}", g.title()));
                self.caption = Some((language, key));
            }
        }
        let Some(state) = self.game.playback() else {
            return Ok(());
        };
        #[cfg(alder_standalone)]
        let (draw, simulate, service, state) = {
            let activity = self.game.menu().activity(
                self.active,
                self.pacer.available(true),
                self.pacer.suspended,
                state.fps,
            );
            let service = !self.pacer.suspended && self.game.service_due();
            (
                activity.present,
                activity.simulate,
                service,
                state.for_window(activity),
            )
        };
        #[cfg(not(alder_standalone))]
        let (draw, simulate, service) = (self.active, self.pacer.available(self.active), false);
        // Service online replies with zero local time when inactive and paused.
        let step = Duration::from_nanos(16_666_667);
        let advance = simulate && !state.paused;
        if (advance || service) && now >= self.last + step {
            self.game.update(if advance {
                now.duration_since(self.last)
            } else {
                Duration::ZERO
            })?;
            self.last = now;
        }
        let policy = match self.pacer.wake(now, draw, state) {
            Wake::Idle => ControlFlow::Wait,
            Wake::At(at) => ControlFlow::WaitUntil(if state.paused {
                at
            } else {
                at.min(self.last + step)
            }),
            Wake::Draw => {
                w.request_redraw();
                ControlFlow::Wait
            }
        };
        #[cfg(alder_standalone)]
        let policy = {
            let policy = if service || (advance && !draw) {
                crate::player_services::Menu::wake_by(policy, self.last + step)
            } else {
                policy
            };
            if self.pacer.available(self.active) {
                self.game.menu().deadline(policy)
            } else {
                policy
            }
        };
        event.set_control_flow(policy);
        Ok(())
    }
    fn handle(&mut self, event: &ActiveEventLoop, action: WindowEvent) -> Result<()> {
        let g = &mut self.game;
        let before = g.playback().filter(|_| !self.smoke && !g.hidden());
        let available = self.pacer.available(self.active);
        #[cfg(alder_standalone)]
        let (draw, paint) = if let Some(state) = before {
            let activity = g.menu().activity(
                self.active,
                self.pacer.available(true),
                self.pacer.suspended,
                state.fps,
            );
            (activity.present, Some(state.for_window(activity)))
        } else {
            (self.active, before)
        };
        #[cfg(not(alder_standalone))]
        let (draw, paint) = (self.active, before);
        #[cfg(alder_standalone)]
        if matches!(
            action,
            WindowEvent::CursorMoved { .. }
                | WindowEvent::CursorLeft { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
        ) {
            if !available {
                return Ok(());
            }
            if matches!(action, WindowEvent::CursorLeft { .. }) {
                g.controls().cursor = None;
            }
            if matches!(
                action,
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }
            ) && g.menu().mouse()
            {
                self.pacer.invalidate();
            }
            if g.settings_open() {
                if let Some(w) = &self.window {
                    let s = w.inner_size();
                    if g.menu().pointer(&action, [s.width, s.height]) {
                        if !g.settings_open() {
                            g.blur()
                        }
                        self.pacer.invalidate();
                    }
                }
                return Ok(());
            }
        }
        match action {
            WindowEvent::CloseRequested => event.exit(),
            WindowEvent::Occluded(hidden) if before.is_some() => {
                self.pacer.occluded = hidden;
                self.pacer.invalidate();
            }
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. } if before.is_some() => {
                if let Some(w) = &self.window {
                    g.display_changed(w);
                }
            }
            WindowEvent::Resized(s) => {
                self.pacer.zero_size = s.width == 0
                    || s.height == 0
                    || self
                        .window
                        .as_ref()
                        .is_some_and(|w| w.is_minimized() == Some(true));
                self.pacer.invalidate();
                if let Some(gpu) = &mut self.gpu
                    && (before.is_none() || !self.pacer.zero_size)
                {
                    gpu.resize(s.width, s.height)?;
                }
            }
            WindowEvent::Focused(active) if !self.smoke && !g.hidden() => {
                g.blur();
                self.active = active || g.background();
                self.last = Instant::now();
                if active
                    && before.is_some()
                    && self.pacer.zero_size
                    && let Some(w) = &self.window
                    && w.is_minimized() != Some(true)
                {
                    let s = w.inner_size();
                    if s.width > 0 && s.height > 0 {
                        self.pacer.zero_size = false;
                        if let Some(gpu) = &mut self.gpu {
                            gpu.resize(s.width, s.height)?;
                        }
                    }
                }
                if active
                    && before.is_none()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            #[cfg(alder_standalone)]
            WindowEvent::KeyboardInput {
                is_synthetic: true, ..
            } => {}
            WindowEvent::KeyboardInput { event: k, .. } => {
                if let PhysicalKey::Code(code) = k.physical_key {
                    #[cfg(alder_standalone)]
                    let code = {
                        if k.repeat || !available {
                            return Ok(());
                        }
                        let Some(action) = g.translate(code, k.state.is_pressed()) else {
                            self.pacer.invalidate();
                            return Ok(());
                        };
                        action
                    };
                    if k.state == ElementState::Released {
                        g.controls().keys.remove(&code);
                    } else if code == Key::Escape {
                        event.exit();
                    } else if !k.repeat && g.controls().keys.insert(code) {
                        self.pacer.invalidate();
                        if matches!(
                            code,
                            Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10
                        ) {
                            if let Some(gpu) = &mut self.gpu
                                && let Some(window) = &self.window
                            {
                                let status = if code == Key::F10 {
                                    gpu.cycle_reflections()
                                } else if code == Key::F9 {
                                    gpu.cycle_levels()
                                } else if code == Key::F8 {
                                    gpu.cycle_bounces()
                                } else if code == Key::F7 {
                                    gpu.cycle_post()
                                } else {
                                    gpu.cycle_light(code == Key::F6)
                                };
                                window.set_title(&format!("{} | {status}", g.title()));
                            }
                        } else {
                            g.button(code)?;
                            if code == Key::F11
                                && let Some(p) = g.playback()
                                && let Some(w) = &self.window
                            {
                                let fps = p.fps.map_or_else(
                                    || {
                                        #[cfg(alder_standalone)]
                                        return crate::game_text::Message::Unlimited
                                            .render(g.menu().language().tag())
                                            .into_owned();
                                        #[cfg(not(alder_standalone))]
                                        "unlimited".to_owned()
                                    },
                                    |n| n.to_string(),
                                );
                                w.set_title(&format!("{} | FPS {fps}", g.title()));
                            }
                        }
                    }
                }
            }

            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                #[cfg(alder_standalone)]
                let drag = {
                    let old = g.controls().drag;
                    g.menu().drag(old, state.is_pressed())
                };
                #[cfg(not(alder_standalone))]
                let drag = state.is_pressed();
                g.controls().drag = drag;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => g.primary(state.is_pressed()),
            WindowEvent::CursorMoved { position, .. } => {
                if let Some((x, y)) = g.controls().cursor.replace((position.x, position.y))
                    && g.controls().drag
                    && g.camera().view != View::Fixed
                {
                    self.pacer.invalidate();
                    #[cfg(alder_standalone)]
                    let sensitivity = g.menu().sensitivity();
                    #[cfg(not(alder_standalone))]
                    let sensitivity = 1.;
                    g.drag(
                        (x - position.x) as f32 * 0.006 * sensitivity,
                        (position.y - y) as f32 * 0.004 * sensitivity,
                    );
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.pacer.invalidate();
                let zoom = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.,
                };
                let cam = g.camera();
                cam.radius = (cam.radius - zoom * 0.55).clamp(2.8, 17.);
            }
            WindowEvent::RedrawRequested if draw && (!self.smoke || self.frames < 9) => {
                let now = Instant::now();
                if let Some(state) = paint {
                    if self.pacer.wake(now, draw, state) != Wake::Draw {
                        return Ok(());
                    }
                    self.pacer.began(now, state);
                }
                let elapsed = now.saturating_duration_since(self.last);
                if g.hidden() {
                    let cadence = Duration::from_nanos(1_000_000_000 / 30);
                    if self.frames != 0 && elapsed < cadence {
                        event.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                            self.last + cadence,
                        ));
                        return Ok(());
                    }
                    event
                        .set_control_flow(winit::event_loop::ControlFlow::WaitUntil(now + cadence));
                }
                self.last = now;
                if self.smoke {
                    if let Some(gpu) = &mut self.gpu {
                        if matches!(self.frames, 1..=5) {
                            gpu.cycle_post();
                            gpu.cycle_bounces();
                        }
                        if matches!(self.frames, 1..=3) {
                            gpu.cycle_levels();
                            gpu.cycle_reflections();
                        }
                        match self.frames {
                            1 | 2 | 8 => {
                                gpu.cycle_light(false);
                            }
                            4 | 6 | 7 => {
                                gpu.cycle_light(true);
                            }
                            _ => {}
                        }
                    }
                    match self.frames {
                        0 => g.button(Key::KeyP)?,
                        2 | 5 => g.button(Key::KeyC)?,
                        3 => g.button(Key::F2)?,
                        6 => g.button(Key::F3)?,
                        _ => {}
                    }
                }
                g.update(if self.smoke {
                    Duration::from_millis(100)
                } else if paint.is_some_and(|s| s.paused) {
                    Duration::ZERO
                } else {
                    elapsed
                })?;
                if let Some(gpu) = &self.gpu
                    && g.present(gpu)?
                {
                    self.frames += 1;
                } else if self.smoke {
                    bail!("Unable to present smoke frame {}", self.frames);
                } else {
                    self.pacer.invalidate();
                }
                if (self.smoke && self.frames >= 9) || g.finished_run() {
                    event.exit();
                } else if before.is_none()
                    && !self.smoke
                    && !g.hidden()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            _ => {}
        }
        if let Some(old) = before {
            if available != self.pacer.available(self.active) {
                self.last = Instant::now();
                self.pacer.reset();
                g.blur();
            }
            if g.playback().is_some_and(|s| old.paused != s.paused) {
                self.last = Instant::now();
                self.pacer.invalidate();
            }
        }
        Ok(())
    }
}

impl<G: Screen<D>, D: DisplayDevice> ApplicationHandler for App<G, D> {
    fn suspended(&mut self, event: &ActiveEventLoop) {
        if self.game.playback().is_some() && !self.smoke && !self.game.hidden() {
            self.pacer.suspended = true;
            self.game.blur();
            event.set_control_flow(winit::event_loop::ControlFlow::Wait);
        }
    }
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if self.pacer.suspended {
            self.pacer.suspended = false;
            self.pacer.reset();
            self.last = Instant::now();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        if self.window.is_some() {
            return;
        }
        let mut setup = || -> Result<_> {
            let window = Arc::new(
                event.create_window(
                    Window::default_attributes()
                        .with_title(self.game.title())
                        .with_fullscreen(self.game.borderless().then(|| {
                            winit::window::Fullscreen::Borderless(event.primary_monitor())
                        }))
                        .with_visible(!self.smoke && !self.game.hidden())
                        .with_inner_size(self.game.window_pixels().map_or_else(
                            || Size::Logical(LogicalSize::new(1280., 720.)),
                            |[w, h]| Size::Physical(PhysicalSize::new(w, h)),
                        ))
                        .with_min_inner_size(LogicalSize::new(640., 360.)),
                )?,
            );
            let mut gpu = self.game.open_device(window.clone())?;
            if let Some(light) = self.game.start_light() {
                gpu.set_light(light);
            }
            Ok((window, gpu))
        };
        match setup() {
            Ok((window, gpu)) => {
                self.game.display_changed(&window);
                #[cfg(alder_standalone)]
                if !self.smoke && !self.game.hidden() {
                    self.active = window.has_focus();
                    self.game.menu().display(&window);
                }
                self.gpu = Some(gpu);
                self.last = Instant::now();
                if self.smoke || self.game.hidden() {
                    event.set_control_flow(winit::event_loop::ControlFlow::Poll);
                } else {
                    window.request_redraw();
                }
                self.window = Some(window);
            }
            Err(e) => {
                self.error = Some(e);
                event.exit();
            }
        }
    }
    fn about_to_wait(&mut self, event: &ActiveEventLoop) {
        if let Err(e) = self.schedule(event) {
            self.error = Some(e);
            event.exit();
            return;
        }
        // A hidden window may never receive a native redraw request on Windows.
        if (self.smoke || self.game.hidden())
            && self.gpu.is_some()
            && !event.exiting()
            && let Err(e) = self.handle(event, WindowEvent::RedrawRequested)
        {
            self.error = Some(e);
            event.exit();
        }
    }
    fn window_event(&mut self, event: &ActiveEventLoop, _id: WindowId, action: WindowEvent) {
        let draw = matches!(action, WindowEvent::RedrawRequested);
        if let Err(e) = self
            .handle(event, action)
            .and_then(|_| if draw { self.schedule(event) } else { Ok(()) })
        {
            self.error = Some(e);
            event.exit();
        }
    }
}

#[cfg(alder_standalone)]
#[test]
fn an_inactive_window_can_repaint_without_advancing_the_recording() {
    use taktvale_windows::player::Inactive;
    let mut p = Pacer::default();
    let state = Playback {
        fps: Some(60),
        paused: false,
    };
    let a = Inactive::Pause.activity(false, true, false, state.fps);
    let paint = state.for_window(a);
    let now = Instant::now();
    assert!(paint.paused);
    assert_eq!(p.wake(now, a.present, paint), Wake::Draw);
    p.began(now, paint);
    let later = now + Duration::from_secs(1);
    assert_eq!(p.wake(later, a.present, paint), Wake::Idle);
    p.invalidate();
    assert_eq!(p.wake(later, a.present, paint), Wake::Draw);
    let again = Inactive::Pause.activity(true, true, false, state.fps);
    assert!(!state.for_window(again).paused);
    assert!(paint.for_window(again).paused);
}

#[cfg(not(fir_creek_standalone))]
pub fn run<G: Screen>(game: G, smoke: bool) -> Result<G> {
    run_with::<Gpu, G>(game, smoke)
}

pub(crate) fn run_with<D: DisplayDevice, G: Screen<D>>(game: G, smoke: bool) -> Result<G> {
    let mut app = App::<G, D> {
        game,
        gpu: None,
        window: None,
        last: Instant::now(),
        frames: 0,
        active: true,
        pacer: Pacer::default(),
        #[cfg(alder_standalone)]
        caption: None,
        smoke,
        error: None,
    };
    let event_loop = EventLoop::new()?;
    event_loop.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e);
    }
    if smoke {
        ensure!(
            app.frames == 9 && app.game.tick() == 54,
            "Smoke test interrupted"
        );
        let gpu = app.gpu.as_ref().expect("Submitted smoke frames");
        println!("{}", gpu.smoke_report(app.frames, app.game.tick()));
    }
    if app.game.hidden() {
        ensure!(
            app.frames > 0 && app.game.finished_run(),
            "Automatic presentation interrupted"
        );
        println!(
            "{}",
            serde_json::json!({"presented":app.frames,"ticks":app.game.tick()})
        );
    }
    if let Some(gpu) = &app.gpu {
        app.game.finish(gpu)?;
    }
    Ok(app.game)
}
