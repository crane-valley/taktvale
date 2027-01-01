use crate::{
    Key,
    desk::Desk,
    gpu::{self, Gpu, Land, adapter, options},
    math::{Camera, View},
};
use anyhow::{Result, anyhow, ensure};
use serde_json::json;
use std::{
    path::PathBuf,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use taktvale_client::{
    self as client, Client, Failure, Frame, Open, Screen, Wait,
    d3d12::Direct3d12,
    gpu::{Acquired, Format, Pace, SurfaceDesc},
    shell::{Button, input::Input},
    windows::{
        player::Activity,
        window::{Config, Size, Window},
    },
};

const IDLE: Duration = Duration::from_millis(16);
const TURNS: u16 = 60;
const SHOWN: Duration = Duration::from_secs(5);
const LONGEST_LOOK: Duration = Duration::from_millis(50);

type Shown<'w> = Screen<'w, Direct3d12, Gpu>;

pub trait Game: Send {
    const TITLE: &'static str;
    fn land(lean: bool) -> Land;
    fn desk(&self) -> &Desk;
    fn desk_mut(&mut self) -> &mut Desk;
    fn button(&mut self, key: Key) -> Result<()>;
    fn update(&mut self, elapsed: Duration) -> Result<()>;
    fn picture<R>(&self, size: [u32; 2], draw: impl FnOnce(&gpu::Frame) -> R) -> Result<R>;
    fn tick(&self) -> u32;
    fn marker(&self) -> u64;
    fn busy(&self) -> bool {
        false
    }
    fn connected(&self) -> bool {
        false
    }
    fn blur(&mut self) {
        self.desk_mut().blur()
    }
    fn primary(&mut self) {}
    fn translate(&mut self, key: Key, pressed: bool) -> Option<Key> {
        let visible = self.desk().menu.visible();
        let action = self.desk_mut().menu.input(key, pressed);
        if self.desk().menu.visible() != visible {
            self.blur()
        }
        action
    }
}

pub fn run<G: Game, T: Send>(
    mut g: G,
    smoke: bool,
    leave: impl FnOnce(G) -> Result<T> + Send,
) -> Result<T> {
    let config = Config {
        title: G::TITLE.into(),
        size: Size::Scaled([1280, 720]),
        full: g.desk().menu.borderless(),
        activate: !smoke,
        assets: PathBuf::new(),
        folder: PathBuf::new(),
    };
    let lean = g.desk().look.lean;
    let land = thread::spawn(move || G::land(lean));
    client::run(&config, move |client| {
        let mut screen = screen(client.window(), &g, land)?;
        if smoke {
            check(client, &mut screen, &mut g)?
        } else {
            play(client, &mut screen, &mut g)?
        }
        let left = leave(g)?;
        if let Some(open) = screen.get() {
            let count = open.device.messages()?;
            ensure!(count == 0, "D3D12 reported {count} warnings")
        }
        drop(screen);
        Ok(left)
    })?
}

fn screen<'w, G: Game>(window: Window<'w>, g: &G, land: JoinHandle<Land>) -> Result<Shown<'w>> {
    let look = g.desk().look;
    let mut land = Some(land);
    let open = move || -> Result<_, Failure> {
        let mut device = Direct3d12::open(options(look))?;
        let desc = SurfaceDesc {
            formats: &[Format::Bgra8Srgb, Format::Rgba8Srgb],
            pace: Pace::Display,
        };
        let surface = device.create_surface(&window, &desc)?;
        // Only the device keeps the land, so a lost one has it built again.
        let land = match land.take() {
            Some(land) => land.join().map_err(|_| "Unable to build the land")?,
            None => G::land(look.lean),
        };
        let content = Gpu::new(&mut device, surface, &land, look)?;
        Ok(Open {
            device,
            surface,
            content,
        })
    };
    Screen::open(open).map_err(|e| anyhow!(e))
}

fn draw(screen: &mut Shown, g: &impl Game, input: &Input) -> Result<Acquired> {
    let shown = screen.draw(input, |o| {
        g.picture(input.size, |f| o.content.draw(&mut o.device, o.surface, f))?
    });
    shown.map_err(|e| anyhow!(e))
}

fn turns(cap: u16) -> u16 {
    TURNS.div_ceil(cap.max(1))
}

fn play(client: &mut Client, screen: &mut Shown, g: &mut impl Game) -> Result<()> {
    let window = client.window();
    let mut hand = Hand::default();
    let (mut wait, mut fps) = (Wait::default(), g.desk().look.fps);
    let mut since = 0u16;
    let mut full = g.desk().menu.borderless();
    g.desk_mut().menu.native_pads(client.native_pads());
    loop {
        client.pads = g.desk().menu.pads();
        let frame = client.frame(wait, fps.map(|cap| cap * turns(cap)));
        since = since.saturating_add(1);
        hand.sees(screen.get().is_some());
        let activity = hand.turn(g, &frame)?;
        if hand.leave || frame.input.stop {
            return Ok(());
        }
        let wanted = g.desk().menu.borderless();
        if std::mem::replace(&mut full, wanted) != wanted {
            window.set_full(full)
        }
        fps = activity.fps;
        wait = Wait {
            ready: None,
            rest: IDLE,
        };
        if hand.stale && since < fps.map_or(1, turns) {
            wait = Wait::default()
        } else if hand.stale {
            hand.stale = draw(screen, g, &frame.input)? != Acquired::Ready;
            wait = screen.wait();
            since = 0
        }
    }
}

fn check(client: &mut Client, screen: &mut Shown, g: &mut impl Game) -> Result<()> {
    let (frames, mut size) = (9, [0; 2]);
    for i in 0..frames {
        let mut input = client.frame(screen.wait(), None).input;
        let keys: &[Key] = match i {
            0 => &[],
            1 | 8 => &[Key::F5],
            2 => &[Key::C, Key::F5],
            3 => &[Key::F2],
            4 | 7 => &[Key::F6],
            5 => &[Key::C],
            _ => &[Key::F3, Key::F6],
        };
        keys.iter().try_for_each(|&key| g.button(key))?;
        g.update(Duration::from_millis(100))?;
        let start = Instant::now();
        while draw(screen, g, &input)? != Acquired::Ready {
            let waits = !input.stop && start.elapsed() < SHOWN;
            ensure!(waits, "The window does not show the game");
            input = client.frame(screen.wait(), None).input
        }
        size = input.size
    }
    let ticks = g.tick();
    ensure!(ticks == 54, "Smoke test interrupted");
    let lost = anyhow!("{}", screen.cause().unwrap_or("The device is gone"));
    let open = screen.get().ok_or(lost)?;
    println!(
        "{}",
        json!({"presented":frames,"ticks":ticks,"size":size,
            "adapter":adapter(&open.device)?,"geometry":open.content.geometry()})
    );
    Ok(())
}

fn zoom(camera: &mut Camera, by: f32) {
    camera.radius = (camera.radius - by * 0.55).clamp(2.8, 17.)
}

#[derive(Default)]
struct Hand {
    last: Input,
    stale: bool,
    shown: bool,
    blind: bool,
    leave: bool,
}

impl Hand {
    fn sees(&mut self, shown: bool) {
        // The first step with a device still holds the time it took to open it.
        let before = std::mem::replace(&mut self.shown, shown);
        self.blind = !(shown && before)
    }

    fn turn(&mut self, g: &mut impl Game, frame: &Frame) -> Result<Activity> {
        let input = &frame.input;
        let last = std::mem::replace(&mut self.last, *input);
        let window = |i: &Input| (i.size, i.hidden, i.active);
        self.stale |= window(input) != window(&last);
        if input.active != last.active {
            g.blur()
        }
        self.keyboard(g, input, &last)?;
        if input.active && !input.hidden {
            self.mouse(g, input, &last);
            self.pad(g, frame)?
        }
        let desk = g.desk();
        self.leave |= desk.menu.exiting();

        let activity = desk
            .menu
            .activity(input.active, !input.hidden, desk.look.fps);
        let runs = !self.blind && activity.simulate && (!desk.paused || g.busy());
        let before = g.marker();
        if runs || g.connected() || g.busy() {
            g.update(if runs { frame.step } else { Duration::ZERO })?
        }
        self.stale |= runs || g.marker() != before;
        Ok(activity)
    }

    fn press(&mut self, g: &mut impl Game, key: Key, down: bool) -> Result<()> {
        self.stale = true;
        let keys = &mut g.desk_mut().controls.keys;
        let held = keys.has(key);
        keys.set(key, down);
        if !down || held {
            return Ok(());
        }
        self.leave |= key == Key::Escape;
        g.button(key)
    }

    fn keyboard(&mut self, g: &mut impl Game, input: &Input, last: &Input) -> Result<()> {
        for &key in Key::ALL {
            let (pressed, down) = (input.pressed.has(key), input.keys.has(key));
            let released = last.keys.has(key) && (pressed || !down);
            for (happened, down) in [
                (released, false),
                (pressed, true),
                (pressed && !down, false),
            ] {
                if !happened {
                    continue;
                }
                self.stale = true;
                if let Some(action) = g.translate(key, down) {
                    self.press(g, action, down)?
                }
            }
        }
        Ok(())
    }

    fn mouse(&mut self, g: &mut impl Game, input: &Input, last: &Input) {
        let turn = input.wheel[1];
        let acted = !input.clicked.is_empty() || turn != 0.;
        let desk = g.desk_mut();
        self.stale |= acted && desk.menu.mouse();
        if desk.menu.visible() {
            if desk.menu.pointer(input) {
                self.stale = true;
                if !desk.menu.visible() {
                    g.blur()
                }
            }
            return;
        }
        if input.clicked.has(Button::Left) {
            self.stale = true;
            g.primary()
        }
        let desk = g.desk_mut();
        let dragged = desk.controls.drag;
        let pressed = input.clicked.has(Button::Right);
        if pressed {
            desk.controls.drag = desk.menu.drag(desk.controls.drag, true)
        }
        if (pressed || last.buttons.has(Button::Right)) && !input.buttons.has(Button::Right) {
            desk.controls.drag = desk.menu.drag(desk.controls.drag, false)
        }
        let [x, y] = [0, 1].map(|i| input.pointer[i] - last.pointer[i]);
        if dragged && [x, y] != [0.; 2] && desk.camera.view != View::Fixed {
            let speed = desk.menu.sensitivity();
            desk.camera.orbit(-x * 0.006 * speed, y * 0.004 * speed);
            self.stale = true
        }
        if turn != 0. {
            zoom(&mut desk.camera, turn);
            self.stale = true
        }
    }

    fn pad(&mut self, g: &mut impl Game, frame: &Frame) -> Result<()> {
        let update = g.desk_mut().menu.process(frame.family, frame.pad);
        self.stale |= update.redraw;
        if update.clear {
            g.blur()
        }
        for (key, down) in update.keys {
            self.press(g, key, down)?
        }
        let camera = &mut g.desk_mut().camera;
        let [x, y] = update.look;
        if update.look != [0.; 2] && camera.view != View::Fixed {
            let step = frame.step.min(LONGEST_LOOK).as_secs_f32();
            camera.orbit(-x * 2.6 * step, -y * 1.8 * step);
            self.stale = true
        }
        if update.zoom != 0. {
            zoom(camera, update.zoom);
            self.stale = true
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
