mod audio;
mod gpu;
mod model;
mod paint;
mod player;

use anyhow::{Context, Result, ensure};
use model::{Action, Clock, Mode, Session};
use paint::{Canvas, H, W};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

fn png(canvas: &Canvas, path: &Path) -> Result<()> {
    let mut encoder = png::Encoder::new(File::create_new(path)?, W, H);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&canvas.0)?;
    Ok(())
}
fn hash(path: &Path) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(path)?)))
}

fn check(worker: &Path) -> Result<()> {
    let mut digests = vec![];
    for hz in [30, 60, 144] {
        let mut clock = Clock::default();
        let mut sim = Session::new(worker, false);
        sim.act(Action::Toggle)?;
        let mut sha = Sha256::new();
        let mut n = 0;
        let mut canvas = Canvas::new();
        for frame in 1..=hz * 10 {
            for _ in 0..clock.advance(frame * 1_000_000_000 / hz - (frame - 1) * 1_000_000_000 / hz)
            {
                let key = [0x99, 0x55, 0x66, 0xaa][n % 4];
                sim.act(Action::Tick(key))?;
                let view = sim.view();
                let row = view.rows.last().unwrap();
                sha.update([row.key]);
                sha.update(row.state.encode());
                sha.update(row.events);
                n += 1;
            }
            canvas.draw(&sim.view(), frame as i32, false, true);
        }
        ensure!(n == 600 && sim.view().state.tick == 600, "Clock mismatch");
        digests.push(format!("{:x}", sha.finalize()));
    }
    ensure!(
        digests.windows(2).all(|x| x[0] == x[1]),
        "Display cadence changed replay"
    );
    let mut live = Session::new(worker, false);
    live.act(Action::Toggle)?;
    let mut emitted = Vec::new();
    for i in 0..120 {
        let a = match i {
            0..48 => 8,
            48..56 => 2,
            _ => 0,
        };
        let b = match i {
            0..32 => 8,
            32..48 => 2,
            48..56 => 4,
            56..88 => 2,
            _ => 8,
        };
        emitted.extend(live.act(Action::Tick(a | (b << 4)))?);
        if live.mode() == Mode::Paused {
            break;
        }
    }
    ensure!(
        live.view().state.done && emitted == [[2, 0], [0, 1]],
        "Moss Vault completion witness"
    );
    let solution_ticks = live.view().state.tick;
    live.act(Action::Replay)?;
    for _ in 0..solution_ticks {
        ensure!(live.act(Action::Tick(0))?.is_empty(), "Replay sound");
    }
    ensure!(
        live.mode() == Mode::Paused && live.view().state.done,
        "Completion replay failed"
    );
    for start in [0, u32::MAX - 12] {
        let map = taktvale_room::fixture();
        let base = taktvale_room::State {
            tick: start,
            ..taktvale_room::SPAWN
        };
        let mut c = taktvale_room::Client::new(worker, map, base);
        let mut keys = [0x12; 12];
        for &k in &keys {
            c.append(&[k])?;
        }
        for i in (0..12).rev().chain(0..12) {
            keys[i] ^= 2;
            c.edit(start + i as u32, keys[i])?;
            let fresh = taktvale_room::reference(&map, base, &keys);
            ensure!(
                c.history.entries().len() == 12
                    && c.history
                        .entries()
                        .iter()
                        .zip(fresh)
                        .all(|(e, s)| (e.state, e.events) == s),
                "Correction {i} at {start}"
            );
        }
        c.confirm()?;
        ensure!(c.edit(start, 0).is_err(), "Edited a confirmed tick");
    }
    let mut sim = Session::new(worker, false);
    ensure!(
        sim.act(Action::Example)?.is_empty() && sim.view().state.done,
        "Example"
    );
    ensure!(sim.act(Action::Edit(0x10))?.is_empty(), "Premature effects");
    ensure!(
        sim.view().changed(3) && sim.view().rows[4].events == [2, 1],
        "First edit"
    );
    sim.act(Action::Select(1))?;
    sim.act(Action::Edit(0x10))?;
    ensure!(
        !sim.view().state.done && sim.act(Action::Confirm)?.is_empty(),
        "Stale suffix"
    );
    sim.act(Action::Example)?;
    ensure!(
        sim.act(Action::Confirm)? == [[2, 0], [0, 1]],
        "Confirmation"
    );
    ensure!(
        sim.act(Action::Confirm)?.is_empty(),
        "Duplicate confirmation"
    );
    sim.act(Action::Replay)?;
    for _ in 0..12 {
        ensure!(
            sim.act(Action::Tick(0))?.is_empty(),
            "Duplicate replay effect"
        );
    }
    ensure!(
        sim.mode() == Mode::Paused && sim.view().state.done,
        "Replay failed"
    );
    sim.act(Action::Reset)?;
    for _ in 0..13 {
        sim.act(Action::Step(2))?;
    }
    ensure!(
        sim.view().pending == 12 && sim.view().state.tick == 12,
        "Window limit"
    );
    println!(
        "{}",
        json!({"worker_sha256":hash(worker)?,"viewer_sha256":hash(&std::env::current_exe()?)?,
        "display_rates":[30,60,144],"ticks_each":600,"trace_sha256":digests,"solution_ticks":solution_ticks,"boundary_edits":48,"corrections":2,"replayed_effects":0})
    );
    Ok(())
}

struct App {
    worker: PathBuf,
    window: Option<Arc<Window>>,
    gpu: Option<gpu::Gpu>,
    player: Option<player::Player>,
    canvas: Canvas,
    start: Instant,
    next: Instant,
    last: Option<Instant>,
    draws: Vec<u64>,
    intervals: Vec<u64>,
    smoke: bool,
    error: Option<String>,
    missed: u32,
}

fn stats(samples: &mut [u64]) -> serde_json::Value {
    samples.sort_unstable();
    let at = |pct: usize| samples[(samples.len() * pct).div_ceil(100) - 1];
    json!({"p50_us":at(50),"p95_us":at(95),"p99_us":at(99),"max_us":at(100)})
}
impl App {
    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title("Taktvale | Moss Vault")
                    .with_inner_size(PhysicalSize::new(W * 2, H * 2))
                    .with_min_inner_size(PhysicalSize::new(W, H)),
            )?,
        );
        let gpu = pollster::block_on(gpu::Gpu::new(window.clone()))?;
        eprintln!("Renderer: {}", gpu.adapter);
        self.gpu = Some(gpu);
        self.window = Some(window);
        self.player = Some(player::Player::spawn(&self.worker, self.smoke));
        self.start = Instant::now();
        self.next = self.start;
        Ok(())
    }
    fn render(&mut self, el: &ActiveEventLoop) -> Result<()> {
        let start = Instant::now();
        let player = self.player.as_ref().unwrap();
        let (v, busy) = player.view();
        self.canvas.draw(
            &v,
            ((self.start.elapsed().as_millis() / 16) % 1_000_000) as i32,
            busy,
            player.state.sound.load(Ordering::Relaxed),
        );
        let gpu = self.gpu.as_mut().unwrap();
        let success = gpu.present(&self.canvas)?;
        let now = Instant::now();
        if self.smoke {
            ensure!(
                !v.failed && self.start.elapsed().as_secs() < 25,
                "Viewer smoke timeout or worker failure"
            );
            if !success {
                self.missed += 1;
            }
            if success
                && self.start.elapsed().as_secs() >= 1
                && let Some(last) = self.last.replace(now)
            {
                self.draws.push(start.elapsed().as_micros() as u64);
                self.intervals
                    .push(now.duration_since(last).as_micros() as u64);
                if self.draws.len() == 300 {
                    let elapsed = self.start.elapsed().as_secs_f64();
                    println!(
                        "{}",
                        json!({"adapter":gpu.adapter,"viewer_sha256":hash(&std::env::current_exe()?)?,
                        "worker_sha256":hash(&self.worker)?,"window":[self.window.as_ref().unwrap().inner_size().width,self.window.as_ref().unwrap().inner_size().height],
                        "frames":300,"skipped":self.missed,"ticks":v.state.tick,"elapsed_s":elapsed,
                        "tick_hz":v.state.tick as f64/elapsed,"submit_fps":300e6/self.intervals.iter().sum::<u64>() as f64,
                        "cpu_draw_submit":stats(&mut self.draws),"present_interval":stats(&mut self.intervals)})
                    );
                    ensure!(v.state.tick >= 295, "Too few simulation steps");
                    el.exit();
                }
            }
        }
        let period = Duration::from_nanos(16_666_667);
        self.next += period;
        if self.next < now {
            self.next = now;
        }
        Ok(())
    }
    fn fail(&mut self, el: &ActiveEventLoop, err: anyhow::Error) {
        self.error = Some(format!("{err:#}"));
        el.exit();
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(e) = self.init(el)
        {
            self.fail(el, e);
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(player) = &self.player else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Focused(on) => player.focus(on),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    if key == KeyCode::Escape {
                        el.exit();
                    } else if !self.smoke {
                        player.input(key, event.state.is_pressed(), event.repeat);
                    }
                }
            }
            WindowEvent::Resized(size) => {
                self.gpu.as_mut().unwrap().resize(size.width, size.height)
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.render(el) {
                    self.fail(el, e)
                }
            }
            _ => (),
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if Instant::now() >= self.next
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next));
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let worker = PathBuf::from(args.next().context("Provide a checked worker executable")?)
        .canonicalize()?;
    let option = args.next().unwrap_or_default();
    if option == "--check" {
        return check(&worker);
    }
    if option == "--preview" {
        let mut sim = Session::new(&worker, false);
        let mut canvas = Canvas::new();
        canvas.draw(&sim.view(), 23, false, true);
        png(&canvas, Path::new("garden.png"))?;
        sim.act(Action::Example)?;
        sim.act(Action::Edit(0x10))?;
        canvas.draw(&sim.view(), 30, false, true);
        return png(&canvas, Path::new("edit.png"));
    }
    ensure!(
        option.is_empty() || option == "--smoke",
        "Unsupported option"
    );
    let el = EventLoop::new()?;
    let mut app = App {
        worker,
        window: None,
        gpu: None,
        player: None,
        canvas: Canvas::new(),
        start: Instant::now(),
        next: Instant::now(),
        last: None,
        draws: vec![],
        intervals: vec![],
        smoke: option == "--smoke",
        error: None,
        missed: 0,
    };
    el.run_app(&mut app)?;
    ensure!(app.error.is_none(), "{}", app.error.unwrap_or_default());
    Ok(())
}
