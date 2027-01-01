mod picture;
mod shape;

use picture::Picture;
use shape::Shape;
use std::{f32::consts::TAU, path::PathBuf, sync::LazyLock};
use taktvale_client::{
    Client, Failure, Frame, Open, Screen,
    d3d12::{Config, Direct3d12},
    gpu::{self, Format, Pace, SurfaceDesc},
    kit, run,
    shell::{Button, Key},
    windows::{
        sound::{Clips, RATE},
        window::{self, Window},
    },
};

const SPEED: f32 = 1.5;

static KNOCK: LazyLock<Vec<i16>> = LazyLock::new(|| {
    let frames = RATE / 10;
    let sample = |i| {
        let fade = 1. - i as f32 / frames as f32;
        let wave = (TAU * 330. * i as f32 / RATE as f32).sin();
        (16_000. * fade.powi(3) * wave) as i16
    };
    (0..frames).map(sample).collect()
});

#[derive(Default)]
struct Game {
    at: [f32; 2],
    pull: f32,
}

impl Game {
    fn step(&mut self, frame: &Frame) {
        let input = &frame.input;
        let [w, h] = input.size.map(|v| v.max(1) as f32);
        let axis = |less, more| f32::from(input.keys.has(more)) - f32::from(input.keys.has(less));
        let keys = [axis(Key::A, Key::D), axis(Key::S, Key::W)];
        let far = SPEED * frame.step.as_secs_f32();
        let push = |i: usize| (keys[i] + frame.pad.left[i]).clamp(-1., 1.);
        self.at = [self.at[0] + push(0) * far, self.at[1] + push(1) * far];
        if input.buttons.has(Button::Left) {
            let [x, y] = input.pointer;
            self.at = [(2. * x - w) / h, 1. - 2. * y / h]
        }
        self.at = [self.at[0].clamp(-w / h, w / h), self.at[1].clamp(-1., 1.)];
        self.pull = frame.pad.raw.triggers[1]
    }
    fn shape(&self, size: [u32; 2]) -> Shape {
        let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
        Shape {
            place: [self.at[0], self.at[1], 0.2 + 0.3 * self.pull, aspect],
            tint: [1., 0.7, 0.3, 1.],
        }
    }
}

fn open(window: Window) -> Result<Open<Direct3d12, Picture>, Failure> {
    let mut device = Direct3d12::open(Config::default())?;
    let desc = SurfaceDesc {
        formats: &[Format::Bgra8Unorm, Format::Rgba8Unorm],
        pace: Pace::Display,
    };
    let surface = device.create_surface(&window, &desc)?;
    let content = Picture::new(&mut device, surface)?;
    Ok(Open {
        device,
        surface,
        content,
    })
}

fn play(client: &mut Client) -> Result<(), Failure> {
    let window = client.window();
    let mut screen = Screen::open(|| open(window))?;
    let clips = Clips::start()?;
    let (mut game, mut full) = (Game::default(), false);
    loop {
        let frame = client.frame(screen.wait(), None);
        let input = &frame.input;
        if input.stop || input.pressed.has(Key::Escape) {
            return Ok(());
        }
        if input.pressed.has(Key::F11) {
            full = !full;
            window.set_full(full)
        }
        if input.clicked.has(Button::Left) {
            clips.play(&KNOCK, 50);
        }
        game.step(&frame);
        let shape = game.shape(input.size);
        screen.draw(input, |o| o.content.draw(&mut o.device, o.surface, &shape))?;
    }
}

fn main() -> Result<(), Failure> {
    let config = window::Config {
        title: "First".into(),
        size: window::Size::Scaled([960, 540]),
        full: false,
        activate: true,
        assets: PathBuf::new(),
        folder: PathBuf::new(),
    };
    run(&config, play)?
}

#[cfg(test)]
mod tests;
