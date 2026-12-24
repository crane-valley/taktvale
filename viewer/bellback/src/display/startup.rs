//! Bring up the painted stage while the CPU generates the landscape.
use super::{
    Image, Mesh, Options, Playback, Session, Stage, Validation, attach, digest, finish, frame,
    ground, layers, sample, timing, world,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use taktvale_d3d12::{Presentation, stage::Preparation, startup_parallelism};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

pub(super) struct Setup {
    parallel: bool,
    world_bytes: usize,
    environment: Duration,
    device: Duration,
    preparation: Preparation,
    upload: Duration,
    rig: Duration,
    total: Duration,
}

pub(super) fn load(
    game: &Session,
    window: Option<Arc<Window>>,
    size: [u32; 2],
    validation: Validation,
    serial: bool,
) -> Result<(Stage, Setup)> {
    let begin = Instant::now();
    let terrain = || -> Result<_> {
        let start = Instant::now();
        let mesh = ground(game)?;
        Ok((mesh, start.elapsed()))
    };
    // Keep device, surface and queue work on the calling thread. Painted
    // landscapes fit the same single page on creation and replacement.
    let device = || -> Result<_> {
        let start = Instant::now();
        let scene = &game.scene;
        let options = Options {
            validation,
            ..Options::default()
        };
        let empty = Mesh::default();
        let world = world(&empty, scene);
        let (stage, preparation) = Stage::prepare(
            window.map(|w| Box::new(w) as _),
            size,
            world,
            options,
            sample(scene),
            !serial,
        )?;
        Ok((stage, preparation, start.elapsed()))
    };
    let ((mesh, environment), (mut stage, preparation, device), parallel) =
        thread::scope(|scope| -> Result<_> {
            if !serial
                && startup_parallelism() > 1
                && let Ok(worker) = thread::Builder::new().spawn_scoped(scope, terrain)
            {
                let result = device();
                let landscape = worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("Landscape worker panicked"))??;
                Ok((landscape, result?, true))
            } else {
                Ok((terrain()?, device()?, false))
            }
        })?;
    let ready = Instant::now();
    let world_bytes = mesh.data.len();
    stage.replace_painted(&mesh.data)?;
    drop(mesh);
    let uploaded = Instant::now();
    let stage = attach(game, stage)?;
    let done = Instant::now();
    Ok((
        stage,
        Setup {
            parallel,
            world_bytes,
            environment,
            device,
            preparation,
            upload: uploaded.duration_since(ready),
            rig: done.duration_since(uploaded),
            total: done.duration_since(begin),
        },
    ))
}

pub(crate) fn measure(
    game: &Session,
    tape: &Playback,
    image: &Image,
    start: Instant,
    present: bool,
    serial: bool,
) -> Result<Value> {
    let draw = |window| -> Result<Value> {
        let scene = &game.scene;
        let opened = Instant::now();
        let (mut stage, setup) = load(game, window, scene.size, Validation::Off, serial)?;
        let bound = Instant::now();
        let mut draw = frame(scene, tape.boundary(), image);
        let overlay = if scene.expedition {
            crate::hud::draw(
                tape,
                image.seat,
                scene.size,
                false,
                true,
                (crate::hud::Driver::Replay, scene.camera.azimuth),
            )
        } else {
            Mesh::default()
        };
        draw.overlay = &overlay.data;
        let (pixels, status) = if present {
            let response = if image.batch.vertices == 0 {
                stage.present(&draw)?
            } else {
                stage.present_posed(&draw, layers(image))?
            };
            (
                None,
                Some(match response {
                    Presentation::Submitted => "submitted",
                    Presentation::Occluded => "occluded",
                    Presentation::Suspended => bail!("Hidden window suspended"),
                }),
            )
        } else {
            (Some(stage.capture_posed(&draw, layers(image))?), None)
        };
        let done = Instant::now();
        let gpu = pixels.as_ref().map(|_| timing(&stage));
        let driver = finish(&mut stage)?;
        Ok(json!({
            "world_bytes":setup.world_bytes,"parallel":setup.parallel,
            "pipeline_threads":setup.preparation.pipeline_threads,
            "us":{
                "before_setup":opened.duration_since(start).as_micros(),
                "environment":setup.environment.as_micros(),
                "device_and_stage":setup.device.as_micros(),
                "platform":setup.preparation.platform.as_micros(),
                "pipelines":setup.preparation.pipelines.as_micros(),
                "upload":setup.upload.as_micros(),
                "rig":setup.rig.as_micros(),
                "setup":setup.total.as_micros(),
                "draw":done.duration_since(bound).as_micros(),
                "through_first_frame":done.duration_since(start).as_micros()
            },
            "rgba_sha256":pixels.as_deref().map(digest), "renderer":driver, "gpu":gpu,
            "present":status
        }))
    };
    if !present {
        return draw(None);
    }
    let [w, h] = game.scene.size;
    let mut probe = Hidden {
        draw: |event: &ActiveEventLoop| {
            let attr = Window::default_attributes()
                .with_visible(false)
                .with_active(false)
                .with_inner_size(PhysicalSize::new(w, h));
            draw(Some(Arc::new(event.create_window(attr)?)))
        },
        result: None,
    };
    EventLoop::new()?.run_app(&mut probe)?;
    probe.result.context("No hidden presentation")?
}

struct Hidden<F> {
    draw: F,
    result: Option<Result<Value>>,
}

impl<F: Fn(&ActiveEventLoop) -> Result<Value>> ApplicationHandler for Hidden<F> {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if self.result.is_none() {
            self.result = Some((self.draw)(event));
        }
        event.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}
