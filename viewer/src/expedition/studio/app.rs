use super::{
    editor::{Command as C, Editor},
    input::Input,
    preview::Preview,
    project::{Project, Session, put, take},
    ui::{Layout, Size},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode as Key, ModifiersState, PhysicalKey},
    window::{Window, WindowId},
};

pub struct Workspace {
    pub ed: Editor,
    pub preview: Preview,
    pub input: Input,
    pub size: Size,
    pub root: PathBuf,
    pub saves: u32,
    pub frames: u64,
    pub recent: Option<PathBuf>,
}
impl Workspace {
    fn layout(&self) -> Layout {
        self.preview.panel(
            &self.ed,
            self.size,
            self.input.cursor,
            self.input.entry.as_ref(),
        )
    }
    pub fn press(&mut self, pan: bool) -> Result<()> {
        let layout = self.layout();
        if let Some(cmd) = self.input.begin(&mut self.ed, &layout, self.size, pan)? {
            self.command(cmd)?;
        }
        Ok(())
    }
    pub fn key(&mut self, key: Key, text: Option<&str>, mods: ModifiersState) -> Result<()> {
        if let Some(cmd) = self.input.key(
            &mut self.ed,
            key,
            text,
            mods.control_key(),
            mods.shift_key(),
        )? {
            self.command(cmd)?;
        }
        Ok(())
    }
    pub fn command(&mut self, cmd: C) -> Result<()> {
        if cmd == C::Import {
            let path = self.root.join("inbox.json");
            let meta = fs::symlink_metadata(&path)
                .context("Put a patch in inbox.json in this workspace")?;
            ensure!(meta.is_file(), "Expected a regular inbox.json file");
            return self.ed.review(take(&path)?);
        }
        if matches!(cmd, C::Accept | C::Reject) {
            return self.ed.decide(cmd == C::Accept);
        }
        if matches!(cmd, C::Save | C::Capture) {
            self.ed.playing = false;
            self.saves += 1;
            let stem = if cmd == C::Save { "save" } else { "capture" };
            let name = format!("{stem}-{:04}", self.saves);
            let dir = self.root.join(&name);
            if cmd == C::Capture {
                self.preview.save(&self.ed, &dir)?;
            } else {
                self.ed.s.export(&dir)?;
            }
            let check: Project = take(&dir.join("project.json"))?;
            ensure!(check == *self.ed.p(), "Saved project does not match");
            self.ed.saved = check.id();
            self.ed.status = format!("Saved  {}", dir.display());
            self.recent = Some(dir);
            return Ok(());
        }
        self.ed.handle(cmd)
    }
    fn draw(&mut self) -> Result<bool> {
        let layout = self.layout();
        let ok = self.preview.show(&self.ed, &layout)?;
        if ok {
            self.frames += 1;
        }
        Ok(ok)
    }
    fn turn(&mut self, event: WindowEvent, mods: ModifiersState) -> Result<()> {
        match event {
            WindowEvent::KeyboardInput { event: k, .. } if k.state.is_pressed() => {
                if let PhysicalKey::Code(key) = k.physical_key
                    && (!k.repeat
                        || self.input.entry.is_some()
                        || matches!(key, Key::ArrowLeft | Key::ArrowRight))
                {
                    self.key(key, k.text.as_deref(), mods)?;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = [
                    position.x as f32 / self.size.scale,
                    position.y as f32 / self.size.scale,
                ];
                self.input.motion(&mut self.ed, p)?;
            }
            WindowEvent::CursorLeft { .. } if !self.input.editing() => {
                self.input.cursor = [-1., -1.]
            }
            WindowEvent::MouseInput { button, state, .. }
                if matches!(button, MouseButton::Left | MouseButton::Right) =>
            {
                if state == ElementState::Pressed {
                    self.press(button == MouseButton::Right)?;
                } else {
                    self.input.end(&mut self.ed)?;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, v) => v,
                    MouseScrollDelta::PixelDelta(v) => v.y as f32 / 42.,
                };
                self.input.wheel(&mut self.ed, self.size, amount)?;
            }
            _ => {}
        }
        Ok(())
    }
}
struct App {
    window: Option<Arc<Window>>,
    work: Option<Workspace>,
    initial: Option<Editor>,
    failure: Option<anyhow::Error>,
    modifiers: ModifiersState,
    root: PathBuf,
    close: Option<Instant>,
    exercise: bool,
    last: Instant,
    refresh: bool,
    pending: bool,
    visible: bool,
}
impl App {
    fn setup(&mut self, event: &ActiveEventLoop) -> Result<()> {
        let ed = self.initial.take().context("Studio already opened")?;
        let window = Arc::new(
            event.create_window(
                Window::default_attributes()
                    .with_visible(false)
                    .with_title(format!(
                        "Taktvale Studio  /  {}  /  {}",
                        ed.p().garden.name(),
                        self.root.display()
                    ))
                    .with_inner_size(LogicalSize::new(1600., 960.))
                    .with_min_inner_size(LogicalSize::new(1040., 660.)),
            )?,
        );
        let size = Size::new(window.inner_size().into(), window.scale_factor() as f32);
        let preview = Preview::new(&ed, Some(window.clone()))?;
        let work = Workspace {
            ed,
            preview,
            input: Input::default(),
            size,
            root: self.root.clone(),
            saves: 0,
            frames: 0,
            recent: None,
        };
        self.work = Some(work);
        self.window = Some(window.clone());
        self.last = Instant::now();
        if self.exercise {
            let work = self.work.as_mut().unwrap();
            exercise(work)?;
            event.exit();
        } else {
            window.set_visible(true);
            window.request_redraw();
        }
        Ok(())
    }
    fn handle(&mut self, event: &ActiveEventLoop, action: WindowEvent) -> Result<()> {
        let (Some(w), Some(work)) = (&self.window, &mut self.work) else {
            return Ok(());
        };
        self.refresh = true;
        match action {
            WindowEvent::CloseRequested => {
                if (work.ed.p().id() != work.ed.saved
                    || work.input.editing()
                    || work.ed.pending.is_some())
                    && !self
                        .close
                        .is_some_and(|v| v.elapsed() < Duration::from_secs(4))
                {
                    work.ed.playing = false;
                    self.close = Some(Instant::now());
                    work.ed.status="Unsaved edits. Save with Ctrl+S or close again within four seconds to discard.".into();
                    return Ok(());
                }
                event.exit();
            }
            WindowEvent::Resized(s) => {
                self.visible = s.width > 0 && s.height > 0;
                if self.visible {
                    work.input.cancel(&mut work.ed)?;
                    work.size = Size::new(s.into(), w.scale_factor() as f32);
                    work.preview.board.resize(s.width, s.height);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                work.size = Size::new(w.inner_size().into(), scale_factor as f32);
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Focused(false) => {
                self.modifiers = ModifiersState::empty();
                work.ed.playing = false;
                work.input.cancel(&mut work.ed)?;
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                work.ed.update(now - self.last)?;
                self.last = now;
                self.refresh = false;
                if self.visible {
                    let presented = work.draw()?;
                    let stats = work.preview.board.gpu.stream_stats();
                    self.pending = !presented || stats["pending"].as_u64().unwrap_or_default() > 0;
                }
            }
            other => {
                if matches!(
                    other,
                    WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. }
                ) {
                    self.close = None;
                }
                let was_playing = work.ed.playing;
                if let Err(e) = work.turn(other, self.modifiers) {
                    work.ed.status = format!("Error  {e}");
                }
                if !was_playing && work.ed.playing {
                    self.last = Instant::now();
                }
            }
        }
        Ok(())
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(e) = self.setup(event)
        {
            self.failure = Some(e);
            event.exit();
        }
    }
    fn window_event(&mut self, event: &ActiveEventLoop, _id: WindowId, action: WindowEvent) {
        if !self.exercise
            && let Err(e) = self.handle(event, action)
        {
            self.failure = Some(e);
            event.exit();
        }
    }
    fn about_to_wait(&mut self, event: &ActiveEventLoop) {
        if self.exercise || event.exiting() {
            return;
        }
        if let (Some(w), Some(work)) = (&self.window, &self.work)
            && self.visible
        {
            let next = self.last + Duration::from_nanos(1_000_000_000 / 60);
            if self.refresh || ((work.ed.playing || self.pending) && Instant::now() >= next) {
                w.request_redraw();
                event.set_control_flow(ControlFlow::Wait);
            } else if work.ed.playing || self.pending {
                event.set_control_flow(ControlFlow::WaitUntil(next));
            } else {
                event.set_control_flow(ControlFlow::Wait);
            }
        } else {
            event.set_control_flow(ControlFlow::Wait);
        }
    }
}
pub fn open(s: Session, out: &Path, exercise: bool) -> Result<Value> {
    fs::create_dir(out).context("Studio needs a new workspace directory")?;
    let root = std::path::absolute(out)?;
    s.export(&root.join("initial"))?;
    let mut app = App {
        window: None,
        work: None,
        initial: Some(Editor::new(s)),
        failure: None,
        modifiers: ModifiersState::empty(),
        root,
        close: None,
        exercise,
        last: Instant::now(),
        refresh: true,
        pending: false,
        visible: true,
    };
    EventLoop::new()?.run_app(&mut app)?;
    if let Some(err) = app.failure {
        return Err(err);
    }
    let w = app.work.context("Studio did not open")?;
    ensure!(w.frames > 0, "No presented frames");
    Ok(
        json!({"version":1,"workspace":w.root,"presented":w.frames,"saves":w.saves,"latest":w.recent,"project":w.ed.s.report()}),
    )
}

// Feed the same hit zones and input methods as a window. This is also usable
// on a hidden surface where the OS may never send a redraw notification.
fn exercise(w: &mut Workspace) -> Result<()> {
    use super::editor::{Field, Selection, Tab};
    let point = |w: &Workspace, button: C| {
        w.layout()
            .hits
            .iter()
            .find(|(_, c)| *c == button)
            .map(|(r, _)| r.mid())
            .with_context(|| format!("Missing control {button:?}"))
    };
    let click = |w: &mut Workspace, button: C| -> Result<()> {
        let pos = point(w, button)?;
        w.input.motion(&mut w.ed, pos)?;
        w.press(false)?;
        w.input.end(&mut w.ed)?;
        ensure!(w.draw()?, "No frame");
        Ok(())
    };
    let drag = |w: &mut Workspace, kind: C, amount: [f32; 2]| -> Result<()> {
        let p = point(w, kind)?;
        w.input.motion(&mut w.ed, p)?;
        w.press(false)?;
        for i in 1..=3 {
            let f = i as f32 / 3.;
            w.input
                .motion(&mut w.ed, [p[0] + amount[0] * f, p[1] + amount[1] * f])?;
        }
        w.input.end(&mut w.ed)?;
        ensure!(w.draw()?, "Drag did not present");
        Ok(())
    };
    let old = w.ed.p().id();
    let trace = w.ed.s.track.digest.clone();
    put(
        &w.root.join("inbox.json"),
        &json!({"version":1,"base":old,"edits":[
            {"op":"light","light":"day"},{"op":"seek","tick":250}
        ]}),
    )?;
    click(w, C::Import)?;
    w.preview.save(&w.ed, &w.root.join("review-test"))?;
    ensure!(
        w.ed.p().tick == 250 && w.ed.pending.is_some(),
        "No patch preview"
    );
    w.key(Key::KeyS, None, ModifiersState::CONTROL)?;
    ensure!(w.saves == 0, "Saved a pending patch");
    click(w, C::Reject)?;
    ensure!(
        old == w.ed.p().id() && w.ed.undo.is_empty(),
        "Discard lost the original"
    );
    w.key(Key::KeyI, None, ModifiersState::CONTROL)?;
    click(w, C::Accept)?;
    ensure!(
        w.ed.p().tick == 250 && w.ed.undo.len() == 1,
        "Missing patch history"
    );
    ensure!(w.command(C::Import).is_err(), "Stale patch accepted");
    click(w, C::Undo)?;
    ensure!(old == w.ed.p().id(), "Undo lost the baseline");
    drag(w, C::Move, [43., -18.])?;
    let orbit = w.ed.p().id();
    ensure!(
        old != orbit && w.ed.undo.len() == 1,
        "Orbit edit was not grouped"
    );
    click(w, C::Undo)?;
    ensure!(old == w.ed.p().id(), "Undo lost the project");
    click(w, C::Redo)?;
    ensure!(orbit == w.ed.p().id(), "Redo lost the orbit");
    click(w, C::Undo)?;
    click(w, C::Value(Field::Fov))?;
    w.key(Key::Digit4, Some("4"), ModifiersState::empty())?;
    w.key(Key::Digit9, Some("9"), ModifiersState::empty())?;
    w.key(Key::Enter, None, ModifiersState::empty())?;
    ensure!(w.ed.p().shot()?.fov_y == 49., "FOV typing failed");
    click(w, C::Duplicate)?;
    click(w, C::Remove)?;
    click(w, C::Light)?;
    click(w, C::Page(Tab::Props))?;
    click(w, C::Add)?;
    drag(w, C::Value(Field::Position(0)), [32., 0.])?;
    click(w, C::Kind)?;
    ensure!(
        w.ed.p().props.len() == 1 && w.ed.s.track.digest == trace,
        "Lamp changed motion"
    );
    click(w, C::Capture)?;
    click(w, C::Page(Tab::Birds))?;
    drag(w, C::Value(Field::Position(2)), [16., 0.])?;
    ensure!(
        w.ed.s.track.digest != trace,
        "Moving a beacon left the history unchanged"
    );
    click(w, C::Undo)?;
    ensure!(w.ed.s.track.digest == trace, "Undo lost the history");
    click(w, C::Page(Tab::Route))?;
    click(w, C::Select(Selection::Leg(2)))?;
    click(w, C::Jump)?;
    ensure!(
        !w.ed.s.track.complete && w.ed.s.track.returns == [309],
        "Missed jump not detected"
    );
    click(w, C::Forward)?;
    click(w, C::Capture)?;
    click(w, C::Undo)?;
    ensure!(
        w.ed.s.track.complete && w.ed.s.track.digest == trace,
        "Jump did not recover"
    );
    click(w, C::Begin)?;
    click(w, C::Play)?;
    w.ed.update(Duration::from_millis(100))?;
    click(w, C::Play)?;
    ensure!(w.ed.p().tick == 6 && !w.ed.playing, "Incorrect playhead");
    click(w, C::NextShot)?;
    w.key(Key::KeyS, None, ModifiersState::CONTROL)?;
    let saved = Session::new(take(&w.recent.as_ref().unwrap().join("project.json"))?)?;
    ensure!(
        saved.project == *w.ed.p() && saved.track.digest == trace,
        "Reload lost edits"
    );
    Ok(())
}
