use crate::{
    frames, models,
    render::{self, Easel, Painter, Scene},
};
use anyhow::{Context, Result, anyhow, ensure};
use std::{
    thread,
    time::{Duration, Instant},
};
use taktvale_client::{
    Client, Failure, Open, Screen, Wait,
    d3d12::Adapter,
    gpu::{Acquired, Format, Pace, SurfaceDesc},
    windows::window::{Config, Size},
};
use taktvale_view::{
    math::{Camera, V, View},
    mesh::{Mesh, STONE},
    overlay,
};
use taktvale_windows::{
    player::{Language, text},
    sound::Stream,
};

fn hud(desktop: bool) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    overlay::rect(&mut data, [4., 4., 124., 32.], V::default(), 1.)?;
    overlay::rect(&mut data, [8., 8., 24., 24.], V::srgb(0x4080c0), 1.)?;
    let white = V::srgb(0xffffff);
    overlay::mask(&mut data, [36., 8.], 8., [(0, 1, 2, 0.5)], white, 1.)?;
    if desktop {
        let label = text::label(Language::English, "Ready", 18).context("missing label")?;
        ensure!(label.spans().len() > 0, "empty label");
        overlay::mask(&mut data, [56., 8.], 1., label.spans(), white, 1.)?;
    }
    Ok(data)
}

const SIZE: [u32; 2] = [640, 360];

fn scene<'a>(solid: &'a [u8], overlay: &'a [u8]) -> Scene<'a> {
    let target = V(0., 0., 0.);
    let lens = Camera::new(View::Orbit).lens(target, target, 16. / 9.);
    Scene {
        clip: lens.clip(),
        eye: lens.eye.array(),
        solid,
        overlay,
        ..Scene::default()
    }
}

fn ground(mesh: &Mesh) -> Vec<u8> {
    let mut all = Mesh::default();
    all.block_rgb(V(0., -0.12, 0.), V(9., 0.2, 9.), V::srgb(0x465469), STONE);
    all.data.extend_from_slice(&mesh.data);
    all.data
}

pub fn warp(mesh: &Mesh) -> Result<()> {
    let overlay = hud(false)?;
    let mut easel = Easel::new(SIZE, Adapter::Warp, &[])?;
    let first = easel.capture(&scene(&ground(mesh), &overlay))?;
    let moved = easel.capture(&scene(&ground(&super::actor(0)), &overlay))?;
    let repeat = easel.capture(&scene(&ground(mesh), &overlay))?;
    assert_eq!(first.len(), 640 * 360 * 4);
    assert_eq!(moved.len(), first.len());
    assert!(first == repeat);
    for (x, y, expected) in [
        (12, 12, [64, 128, 192]),
        (40, 20, [188; 3]),
        (40, 12, [0; 3]),
    ] {
        let start = 4 * (y * 640 + x);
        let rgb = &first[start..start + 3];
        ensure!(
            rgb.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
            "unexpected overlay colour at ({x}, {y}): {rgb:?}"
        );
    }
    let changed = first
        .as_chunks::<4>()
        .0
        .iter()
        .zip(moved.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    ensure!(
        changed > 0 && changed < 640 * 360,
        "unexpected pixel change"
    );
    println!("captured {changed}");
    Ok(())
}

fn show(client: &mut Client, mesh: &Mesh) -> Result<()> {
    let input = client.frame(Wait::default(), None).input;
    ensure!(
        input.size == SIZE,
        "unexpected window size {:?}",
        input.size
    );
    let window = client.window();
    let pair = models::pair()?;
    let open = || -> Result<_, Failure> {
        let mut device = render::device(Adapter::Warp)?;
        let desc = SurfaceDesc {
            formats: &[Format::Bgra8Srgb, Format::Rgba8Srgb],
            pace: Pace::Display,
        };
        let surface = device.create_surface(&window, &desc)?;
        let images = render::all_images(pair.iter().map(|(_, model)| model));
        let content = Painter::new(&mut device, surface, &images)?;
        Ok(Open {
            device,
            surface,
            content,
        })
    };
    let mut screen = Screen::open(open).map_err(|e| anyhow!(e))?;
    let (solid, overlay) = (ground(mesh), hud(true)?);
    let mut poses = Default::default();
    for scene in [
        scene(&solid, &overlay),
        frames::scene(&pair, &mut poses, 0.5)?,
    ] {
        let drawn = screen.draw(&input, |o| o.content.draw(&mut o.device, o.surface, &scene));
        let drawn = drawn.map_err(|e| anyhow!(e))?;
        ensure!(drawn == Acquired::Ready, "frame not submitted: {drawn:?}")
    }
    println!("presented");
    Ok(())
}

pub fn window(mesh: &Mesh) -> Result<()> {
    let config = Config {
        title: "Taktvale consumer".into(),
        size: Size::Pixels(SIZE),
        full: false,
        activate: false,
        assets: Default::default(),
        folder: Default::default(),
    };
    taktvale_client::run(&config, |client| show(client, mesh))?
}

pub fn sound() -> Result<()> {
    const HALF: i16 = 480;
    let mut pulse = (0..HALF).chain(-HALF..0).map(|v| f32::from(v) / 32768.);
    let stream = Stream::start(move |out| {
        for (frame, v) in out.iter_mut().zip(&mut pulse) {
            *frame = [v; 2]
        }
    })?;
    let start = Instant::now();
    while stream.heard() < 10 * HALF as u64 || stream.status().delay == 0 {
        ensure!(!stream.status().silent, "audio endpoint unavailable");
        ensure!(start.elapsed() < Duration::from_secs(5), "audio timed out");
        thread::sleep(Duration::from_millis(5));
    }
    let status = stream.status();
    ensure!(
        !status.silent && status.opened == 1,
        "audio endpoint changed: {status:?}"
    );
    println!("heard {}", 2 * HALF);
    Ok(())
}
