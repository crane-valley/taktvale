//! Inspect only confirmed samples. Input changes the selected observation,
//! never the simulation clock. An idle finder has no redraw deadline.
use crate::{
    digest,
    photo::{self, District},
    session::{Action, Trip, hud},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use taktvale_d3d12::Presentation;
use taktvale_view::rig::Book;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

mod controls;

pub fn preview(trip: &Trip, path: &Path) -> Result<Value> {
    ensure!(!path.try_exists()?, "Choose a new PNG path");
    let (book, ready) = photo::prepare(trip.film, &trip.camera, false, false)?;
    let cue = trip.camera.cues[0];
    let image = trip.camera.frame(trip.film, &cue, &book)?;
    let overlay = hud::draw(trip, false, None)?;
    let (mut district, _) = District::open(image.chart, &trip.camera, &book, false, None, ready)?;
    let (view, pose, _) = district.draw(&trip.camera, &image, cue.tick, &overlay.data)?;
    let pixels = district.stage.capture_posed(&view, pose)?;
    let info = district.finish()?;
    let png = photo::save(path, trip.camera.size, &pixels)?;
    Ok(
        json!({"ok":true,"session":trip.report()?,"stage":info,"png_sha256":png,"rgba_sha256":digest(&pixels)}),
    )
}

struct Display {
    district: District,
    window: Arc<Window>,
}
struct Finder<'a> {
    trip: Trip<'a>,
    book: Book,
    ready: Option<photo::Ready>,
    display: Option<Display>,
    tour: Option<VecDeque<Action>>,
    failed: Option<anyhow::Error>,
    next: Instant,
    open_time: Duration,
    frames_time: Duration,
    exit_at: Option<Instant>,
    hint: Option<&'static str>,
    active: bool,
    minimized: bool,
    covered: bool,
    dirty: bool,
    help: bool,
    print: bool,
    frames: u64,
    occluded: u64,
    relocations: u64,
}

impl Finder<'_> {
    fn open(&mut self, event: &ActiveEventLoop) -> Result<()> {
        if self.display.is_some() {
            return Ok(());
        }
        let opened = Instant::now();
        let hidden = self.tour.is_some();
        let [w, h] = self.trip.camera.size;
        let attributes = Window::default_attributes()
            .with_title("Taktvale   /   Ridgewater")
            .with_inner_size(PhysicalSize::new(w, h))
            .with_resizable(false)
            .with_active(!hidden)
            .with_visible(!hidden);
        let window = Arc::new(event.create_window(attributes)?);
        let chart = self.trip.camera.cues[0].camera(self.trip.film)?.0;
        let (district, _) = District::open(
            chart,
            &self.trip.camera,
            &self.book,
            hidden,
            Some(window.clone()),
            self.ready.take(),
        )?;
        self.open_time += opened.elapsed();
        self.active = hidden || window.has_focus();
        self.display = Some(Display { district, window });
        self.minimized = false;
        self.covered = false;
        self.dirty = true;
        Ok(())
    }
    fn close(&mut self) -> Result<Option<Value>> {
        self.display
            .take()
            .map(|mut d| d.district.finish())
            .transpose()
    }
    fn draw(&mut self) -> Result<()> {
        let Self {
            trip,
            book,
            display,
            ..
        } = self;
        let cue = trip.camera.cues[0];
        let image = trip.camera.frame(trip.film, &cue, book)?;
        let overlay = hud::draw(trip, self.help, self.hint)?;
        let display = display.as_mut().context("Missing finder window")?;
        let district = &mut display.district;
        if district.relocate(image.chart)? {
            self.relocations += 1;
        }
        let (view, pose, _) = district.draw(&trip.camera, &image, cue.tick, &overlay.data)?;
        match district.stage.present_posed(&view, pose)? {
            Presentation::Submitted => {}
            Presentation::Occluded => self.occluded += 1,
            Presentation::Suspended => bail!("Finder surface is unavailable"),
        }
        self.frames += 1;
        self.dirty = false;
        self.next = Instant::now() + Duration::from_millis(34);
        if self.tour.is_none() {
            let n = trip.kept();
            display.window.set_title(&format!(
                "Ridgewater    /    Tick {}    /    {} kept    /    H for controls",
                cue.tick, n
            ));
        }
        Ok(())
    }
    fn schedule(&mut self, event: &ActiveEventLoop) -> Result<()> {
        event.set_control_flow(ControlFlow::Wait);
        if event.exiting()
            || self.display.is_none()
            || self.minimized
            || self.covered
            || !self.active
        {
            return Ok(());
        }
        if !self.dirty && self.tour.is_none() {
            return Ok(());
        }
        if Instant::now() < self.next {
            event.set_control_flow(ControlFlow::WaitUntil(self.next));
            return Ok(());
        }
        if !self.dirty
            && let Some(queue) = self.tour.as_mut()
            && let Some(step) = queue.pop_front()
        {
            self.trip.act(step)?;
        }
        let before = Instant::now();
        self.draw()?;
        self.frames_time += before.elapsed();
        if let Some(queue) = &self.tour {
            if queue.is_empty() {
                self.print = self.trip.complete();
                event.exit();
            } else {
                event.set_control_flow(ControlFlow::WaitUntil(self.next));
            }
        }
        Ok(())
    }
    fn fail(&mut self, event: &ActiveEventLoop, error: anyhow::Error) {
        self.failed.get_or_insert(error);
        event.exit();
    }
}

impl ApplicationHandler for Finder<'_> {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if let Err(error) = self.open(event) {
            self.fail(event, error)
        }
    }
    fn suspended(&mut self, event: &ActiveEventLoop) {
        if let Err(error) = self.close() {
            self.fail(event, error)
        }
    }
    fn window_event(&mut self, event: &ActiveEventLoop, id: WindowId, msg: WindowEvent) {
        if self.display.as_ref().is_some_and(|d| d.window.id() == id)
            && let Err(error) = self.input(event, msg)
        {
            self.fail(event, error)
        }
    }
    fn about_to_wait(&mut self, event: &ActiveEventLoop) {
        if let Err(error) = self.schedule(event) {
            self.fail(event, error)
        }
        if event.exiting() {
            // On Windows winit 0.30 can still enter the pending wait before
            // observing an exit requested from this callback.
            self.exit_at = Some(Instant::now());
            event.set_control_flow(ControlFlow::Poll);
        }
    }
}

fn resume<'a>(trip: &mut Trip, flags: &'a [String]) -> Result<&'a [String]> {
    if let [mode, source, rest @ ..] = flags
        && mode == "--resume"
    {
        trip.replay(&trip.load(source)?)?;
        Ok(rest)
    } else {
        Ok(flags)
    }
}

pub fn startup(mut trip: Trip, flags: &[String], probe: crate::startup::Probe) -> Result<Value> {
    use crate::startup::Output;
    ensure!(
        resume(&mut trip, flags)?.is_empty(),
        "Expected [--resume STEPS]"
    );
    let (book, mut ready) = photo::prepare(trip.film, &trip.camera, false, probe.late)?;
    if probe.present
        && let Some(opening) = &mut ready
    {
        opening.start_window_queue();
    }
    probe.run(trip.camera.size, |window, clock| {
        let present = window.is_some();
        let cue = trip.camera.cues[0];
        let chart = cue.camera(trip.film)?.0;
        let (mut district, setup) =
            District::open(chart, &trip.camera, &book, false, window, ready)?;
        let image = trip.camera.frame(trip.film, &cue, &book)?;
        let overlay = hud::draw(&trip, false, None)?;
        let (view, pose, _) = district.draw(&trip.camera, &image, cue.tick, &overlay.data)?;
        let output = if present {
            Output::Present(district.stage.present_posed(&view, pose)?)
        } else {
            Output::Pixels(district.stage.capture_posed(&view, pose)?)
        };
        let render = clock.report(&mut district.stage, setup, output)?;
        Ok((trip.report()?, render))
    })
}

pub fn play(mut trip: Trip, raw: &[u8], root: &Path, flags: &[String]) -> Result<Value> {
    ensure!(!root.try_exists()?, "Choose a fresh journal directory");
    let flags = resume(&mut trip, flags)?;
    let tour = match flags {
        [] => None,
        [mode, source] if mode == "--smoke" => {
            let steps = trip.load(source)?;
            ensure!(
                steps.len() <= 48,
                "A hidden playback accepts up to 48 commands"
            );
            Some(VecDeque::from(steps))
        }
        _ => bail!("Expected play FILE BRIEF NEW_JOURNAL [--resume STEPS] [--smoke STEPS]"),
    };
    let (book, mut ready) = photo::prepare(trip.film, &trip.camera, tour.is_some(), false)?;
    if let Some(opening) = &mut ready {
        opening.start_window_queue();
    }
    let mut app = Finder {
        trip,
        book,
        ready,
        display: None,
        tour,
        failed: None,
        next: Instant::now(),
        exit_at: None,
        open_time: Duration::ZERO,
        frames_time: Duration::ZERO,
        hint: None,
        active: false,
        minimized: false,
        covered: false,
        dirty: true,
        frames: 0,
        occluded: 0,
        relocations: 0,
        print: false,
        help: false,
    };
    let start = Instant::now();
    let result = EventLoop::new()?.run_app(&mut app);
    let elapsed = start.elapsed();
    let after_exit = app.exit_at.map(|t| t.elapsed().as_micros());
    let stage = app.close();
    if app.frames > 0 {
        app.trip.save(root, raw)?;
    }
    result?;
    if let Some(e) = app.failed {
        return Err(e);
    }
    let stage = stage?;
    ensure!(app.frames > 0, "No view presented");
    let album = if app.print {
        Some(
            app.trip
                .print(raw, &root.join("Album"), app.tour.is_some())?,
        )
    } else {
        None
    };
    Ok(
        json!({"ok":true,"session":app.trip.report()?,"stage":stage,"frames":app.frames,"relocations":app.relocations,
        "wall_us":{"event_loop":elapsed.as_micros(),"open":app.open_time.as_micros(),"draw":app.frames_time.as_micros(),"exit_from_wait":after_exit},
        "occluded":app.occluded,"album":album,"hidden":app.tour.is_some()}),
    )
}
