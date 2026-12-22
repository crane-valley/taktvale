use super::{
    Client, Selection, Site, animate,
    display::Display,
    frame, geometry,
    renderer::Recorder,
    scene::{Shot, vec3},
    trail,
};
use crate::{
    Controls,
    gpu::timing,
    math::{Camera, Lens, V, View},
    mesh::Mesh,
    shell::{self, Screen},
};
use anyhow::Result;
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
    time::{Duration, Instant},
};
use winit::keyboard::KeyCode as Key;

pub fn run(
    site: Arc<Site>,
    tour: bool,
    smoke: bool,
    display: Display,
    backend: Selection,
) -> Result<()> {
    shell::run_with::<Client, _>(Player::new(site, tour, smoke, display, backend)?, smoke)?;
    Ok(())
}

fn set_pose(camera: &mut Camera, shot: Shot) -> Result<()> {
    let f = shot.lens(1.)?.forward;
    camera.eye = vec3(shot.eye);
    camera.azimuth = (-f.0).atan2(-f.2);
    camera.pitch = (-f.1).asin();
    camera.radius = 12.0 / shot.focal;
    Ok(())
}

struct Player {
    site: Arc<Site>,
    controls: Controls,
    mesh: Mesh,
    camera: Camera,
    tick: u32,
    carry: u64,
    tour: bool,
    paused: bool,
    on_foot: bool,
    bookmark: Option<usize>,
    focus: [f32; 2],
    smoke: bool,
    display: Display,
    recorder: RefCell<Option<Recorder>>,
    cut: Cell<bool>,
    tour_at_start: bool,
    monitor: serde_json::Value,
}
impl Player {
    fn new(
        site: Arc<Site>,
        tour: bool,
        smoke: bool,
        display: Display,
        backend: Selection,
    ) -> Result<Self> {
        let mut camera = Camera::new(View::Free);
        let first = site.view("walk", 0)?;
        set_pose(&mut camera, first)?;
        let mut mesh = geometry(&site, backend, true, first);
        mesh.creek_timestamps = display.profile.is_some_and(|r| r.timestamps);
        Ok(Self {
            display,
            mesh,
            recorder: RefCell::new(None),
            cut: Cell::new(false),
            tour_at_start: tour,
            monitor: serde_json::Value::Null,
            site,
            camera,
            tick: 0,
            carry: 0,
            tour,
            paused: false,
            on_foot: false,
            bookmark: None,
            focus: [4., 0.],
            smoke,
            controls: Controls::empty(),
        })
    }
    fn lens(&self, aspect: f32) -> Lens {
        let mut lens = self.camera.lens(V::default(), V::default(), aspect);
        lens.focal = (12. / self.camera.radius).clamp(0.75, 5.);
        lens
    }
    fn pose(&self) -> Shot {
        let lens = self.lens(1.);
        Shot {
            eye: lens.eye.array(),
            aim: (lens.eye + lens.forward * self.focus[0]).array(),
            focal: lens.focal,
            aperture_mm: self.focus[1],
        }
    }
    fn take_over(&mut self) {
        self.tour = false;
        self.focus = [4., 0.];
    }
    fn step(&mut self) -> Result<()> {
        self.tick = (self.tick + 1) % 1_000_001;
        let (x, z) = self.controls.axes();
        let walking = x != 0 || z != 0;
        let crouch = self.controls.keys.contains(&Key::KeyC);
        if walking || crouch {
            self.take_over();
            self.on_foot = true;
        }
        if self.tour {
            let length = self.site.scene.end() + 121;
            let shot = trail::route(&self.site.scene, self.site.ground, self.tick % length);
            set_pose(&mut self.camera, shot)?;
        } else if self.on_foot {
            let mut p = self.camera.eye;
            if walking {
                let delta = V(x as f32, 0., z as f32).unit().offset(self.camera.azimuth);
                let speed = if crouch {
                    0.76
                } else if self.controls.keys.contains(&Key::ShiftLeft) {
                    3.4
                } else {
                    1.44
                };
                p = trail::slide(&self.site.obstacles, p, delta * (speed / 60.));
            }
            self.camera.eye = trail::follow(self.site.ground, p, crouch);
        }
        Ok(())
    }
}
impl Screen<Client> for Player {
    fn playback(&self) -> Option<shell::Playback> {
        Some(self.display.state(self.paused))
    }
    fn borderless(&self) -> bool {
        self.display.fullscreen
    }
    fn display_changed(&mut self, w: &winit::window::Window) {
        if self.display.profile.is_some() {
            self.monitor=w.current_monitor().map_or(serde_json::Value::Null,|m|{
                let s=m.size();
                serde_json::json!({"size":[s.width,s.height],"refresh_millihertz":m.refresh_rate_millihertz(),"borderless":self.display.fullscreen})
            });
        }
    }
    fn window_pixels(&self) -> Option<[u32; 2]> {
        self.display.size
    }
    fn title(&self) -> &'static str {
        "Taktvale | Fir Creek | WASD to walk, hold right mouse to look, T for tour, F11 for FPS"
    }
    fn controls(&mut self) -> &mut Controls {
        &mut self.controls
    }
    fn camera(&mut self) -> &mut Camera {
        &mut self.camera
    }
    fn geometry(&self) -> &Mesh {
        &self.mesh
    }
    fn tick(&self) -> u32 {
        self.tick
    }
    fn drag(&mut self, x: f32, y: f32) {
        self.take_over();
        self.camera.orbit(x, y);
    }
    fn button(&mut self, key: Key) -> Result<()> {
        match key {
            Key::KeyR | Key::KeyT => {
                self.tour = key == Key::KeyT;
                self.bookmark = None;
                self.focus = [4., 0.];
                self.cut.set(true);
                self.tick = 0;
                self.carry = 0;
                self.paused = false;
                self.on_foot = false;
                set_pose(&mut self.camera, self.site.view("walk", 0)?)?;
            }
            Key::F11 => self.display.cycle(),
            Key::Space => self.paused = !self.paused,
            Key::KeyN if self.paused => self.step()?,
            Key::KeyP if !self.smoke && self.display.profile.is_none() => println!(
                "{}",
                serde_json::json!({"tick":self.tick,"camera":self.pose()})
            ),
            _ => {
                let shortcuts = [
                    Key::Digit1,
                    Key::Digit2,
                    Key::Digit3,
                    Key::Digit4,
                    Key::Digit5,
                    Key::Digit6,
                    Key::Digit7,
                    Key::Digit8,
                    Key::Digit9,
                    Key::Digit0,
                ];
                let count = self.site.scene.cameras.len();
                let choice = match key {
                    Key::BracketLeft => Some((self.bookmark.unwrap_or(0) + count - 1) % count),
                    Key::BracketRight => Some(self.bookmark.map_or(0, |i| (i + 1) % count)),
                    _ => shortcuts.iter().position(|&k| key == k),
                };
                if let Some(i) = choice
                    && let Some(&shot) = self.site.scene.cameras.values().nth(i)
                {
                    self.cut.set(true);
                    self.bookmark = Some(i);
                    self.take_over();
                    self.on_foot = false;
                    self.focus = shot.focus();
                    set_pose(&mut self.camera, shot)?;
                }
            }
        }
        Ok(())
    }
    fn update(&mut self, elapsed: Duration) -> Result<()> {
        if !self.paused {
            self.carry += elapsed.as_nanos().min(250_000_000) as u64 * 60;
            while self.carry >= 1_000_000_000 {
                self.carry -= 1_000_000_000;
                self.step()?;
            }
        }
        Ok(())
    }
    fn present(&self, gpu: &Client) -> Result<bool> {
        let now = Instant::now();
        if self.cut.replace(false) {
            gpu.reset_history();
        }
        let moving = animate(&self.site, self.tick, self.focus);
        let frame = frame(&moving, self.lens(gpu.aspect()), self.tick);
        if let Some(request) = self.display.profile {
            let mut state = self.recorder.borrow_mut();
            let recorder =
                state.get_or_insert_with(|| Recorder::new(gpu, request, timing::Path::Window));
            recorder.draw(gpu, &frame, self.tick, now, self.playback())
        } else {
            gpu.present_with_detail(&frame, self.paused)
        }
    }
    fn finished_run(&self) -> bool {
        self.recorder.borrow().as_ref().is_some_and(Recorder::done)
    }
    fn finish(&mut self, gpu: &Client) -> Result<()> {
        if let Some(record) = self.recorder.get_mut().take() {
            let camera = if self.tour_at_start { "tour" } else { "play" };
            let mut report = record.finish(gpu)?;
            report["monitor_at_exit"] = self.monitor.take();
            super::bench::output(report, &self.site, camera)?;
        }
        Ok(())
    }
}
