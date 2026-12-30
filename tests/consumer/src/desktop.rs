use anyhow::{Context, Result, ensure};
use std::{
    thread,
    time::{Duration, Instant},
};
use taktvale_d3d12::{
    Adapter, Options, Presentation,
    stage::{DeviceRequest, Frame, Lighting, Sampling, Stage, World},
};
use taktvale_view::{
    math::{Camera, V, View},
    mesh::{Mesh, STONE},
    overlay,
};
use taktvale_windows::{
    player::{Language, text},
    sound::Output,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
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

fn draw(mesh: &Mesh, window: Option<Window>) -> Result<()> {
    let mut terrain = Mesh::default();
    terrain.block_rgb(V(0., -0.12, 0.), V(9., 0.2, 9.), V::srgb(0x465469), STONE);
    let scene = World {
        vertices: &terrain.data,
        shadow: 512,
        lamp_shadow: 0,
        background: [0.03, 0.04, 0.05],
    };
    let size = [640, 360];
    let options = Options {
        adapter: Adapter::Warp,
        ..Options::default()
    };
    let target = V(0., 0., 0.);
    let lens = Camera::new(View::Orbit).lens(target, target, 16. / 9.);
    let light = Lighting {
        clip: lens.clip(),
        shadow: [[0.17, 0., 0., 0.], [0., 0., 0.17, 0.], [0., -0.05, 0., 0.6]],
        eye: lens.eye.array(),
        seconds: 0.,
        toward_sun: [0., 1., 0.],
        normal_bias: 0.01,
        sunlight: [0.65; 3],
        depth_bias: 0.001,
        sky: [0.3; 3],
        ground: [0.2; 3],
        mist: [0.; 3],
        fog_density: 0.,
        lamp: [0.; 3],
        lamp_radius: 0.,
        emission: [0.; 3],
    };
    let overlay = hud(window.is_some())?;
    let frame = Frame {
        light,
        actors: &mesh.data,
        overlay: &overlay,
    };
    if let Some(window) = window {
        let request = DeviceRequest::from(options).without_pipeline_cache();
        let mut stage = request.window(&window, size, scene, Sampling::Single)?;
        ensure!(
            stage.present(&frame)? == Presentation::Submitted,
            "frame not submitted"
        );
        super::frames::present(stage)?;
        println!("presented");
    } else {
        let mut stage = Stage::offscreen(size, scene, options)?;
        let first = stage.capture(&frame)?;
        let moved = stage.capture(&Frame {
            light,
            actors: &super::actor(0).data,
            overlay: &overlay,
        })?;
        let repeat = stage.capture(&frame)?;
        stage.finish()?;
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
    }
    Ok(())
}

pub fn warp(mesh: &Mesh) -> Result<()> {
    draw(mesh, None)
}

struct Client<'a> {
    mesh: &'a Mesh,
    result: Option<Result<()>>,
}

impl ApplicationHandler for Client<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_visible(false)
            .with_inner_size(PhysicalSize::new(640, 360));
        self.result = Some((|| {
            draw(self.mesh, Some(event_loop.create_window(attributes)?))
        })());
        event_loop.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

pub fn window(mesh: &Mesh) -> Result<()> {
    let mut client = Client { mesh, result: None };
    EventLoop::new()?.run_app(&mut client)?;
    client.result.context("window never opened")?
}

pub fn sound() -> Result<()> {
    // A short, quiet, synthetic pulse. No asset or decoder is required.
    static PULSE: [i16; 960] = {
        let mut samples = [0; 960];
        let mut i = 0;
        while i < 480 {
            samples[i] = i as i16;
            samples[959 - i] = -(i as i16);
            i += 1;
        }
        samples
    };
    let output = Output::start()?;
    let wait = |ready: fn(&Output) -> bool| -> Result<()> {
        let start = Instant::now();
        while !ready(&output) {
            ensure!(!output.stopped(), "audio endpoint unavailable");
            ensure!(start.elapsed() < Duration::from_secs(5), "audio timed out");
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    };
    wait(Output::opened)?;
    assert!(!output.play(&[], 10));
    ensure!(output.play(&PULSE, 10), "audio worker disconnected");
    wait(|out| out.submitted() == 1)?;
    println!("submitted 1");
    Ok(())
}
