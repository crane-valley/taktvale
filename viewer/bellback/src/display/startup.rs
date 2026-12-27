//! Bring up the painted stage while the CPU generates the landscape.
use super::{
    Image, Mesh, Options, Playback, Session, Stage, Validation, attach, digest, finish, frame,
    ground, layers, sample, timing, world,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use taktvale_d3d12::{
    Presentation,
    stage::{DeviceRequest, DeviceStart, Materials, Preparation},
    startup_parallelism,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

fn eager(op: &str, args: &[String]) -> bool {
    matches!(op, "watch" | "play")
        || (op == "startup"
            && matches!(args, [mode] if matches!(mode.as_str(), "frame" | "present")))
}

pub(crate) fn begin(op: &str, args: &[String]) -> Option<DeviceStart> {
    if eager(op, args) {
        DeviceStart::begin()
    } else {
        None
    }
}

pub(super) struct Ready {
    device: DeviceRequest,
    landscape: (Mesh, Duration),
}

fn terrain(game: &Session) -> Result<(Mesh, Duration)> {
    let start = Instant::now();
    let mesh = ground(game)?;
    Ok((mesh, start.elapsed()))
}

pub(super) fn prepare(
    game: &Session,
    start: Option<DeviceStart>,
    present: bool,
) -> Result<Option<Ready>> {
    let Some(start) = start else { return Ok(None) };
    let landscape = terrain(game)?;
    let mut device = start.finish()?;
    if present {
        device.start_window_queue();
    }
    Ok(Some(Ready { device, landscape }))
}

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
    early: Option<Ready>,
) -> Result<(Stage, Setup)> {
    let begin = Instant::now();
    let (request, landscape) = match early {
        Some(ready) => {
            ensure!(
                validation == Validation::Off && !serial,
                "An early device requires parallel startup with validation off"
            );
            (ready.device, Some(ready.landscape))
        }
        None => {
            let options = Options {
                validation,
                ..Options::default()
            };
            (options.into(), None)
        }
    };
    // Keep surface setup and submission on the calling thread. Painted
    // landscapes fit the same single page on creation and replacement.
    let prepared = landscape.is_some();
    let device = |initial: &Mesh| -> Result<_> {
        let start = Instant::now();
        let scene = &game.scene;
        let world = world(initial, scene);
        let materials = if scene.expedition {
            Materials::All
        } else {
            Materials::NoTrail
        };
        let (stage, preparation) = Stage::prepare_with_materials(
            window.map(|w| Box::new(w) as _),
            size,
            world,
            request,
            sample(scene),
            materials,
            !serial,
        )?;
        Ok((stage, preparation, start.elapsed()))
    };
    let ((mesh, environment), (mut stage, preparation, device), parallel) =
        thread::scope(|scope| -> Result<_> {
            if let Some(landscape) = landscape {
                let opened = device(&landscape.0)?;
                return Ok((landscape, opened, true));
            }
            if !serial
                && startup_parallelism() > 1
                && let Ok(worker) = thread::Builder::new().spawn_scoped(scope, || terrain(game))
            {
                let result = device(&Mesh::default());
                let landscape = worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("Landscape worker panicked"))??;
                Ok((landscape, result?, true))
            } else {
                Ok((terrain(game)?, device(&Mesh::default())?, false))
            }
        })?;
    let ready = Instant::now();
    let world_bytes = mesh.data.len();
    if !prepared {
        stage.replace_painted(&mesh.data)?;
    }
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
    device: Option<DeviceStart>,
) -> Result<Value> {
    let preparing = Instant::now();
    let early = prepare(game, device, present)?;
    let window_start = Instant::now();
    let draw = |window| -> Result<Value> {
        let scene = &game.scene;
        let opened = Instant::now();
        let (mut stage, setup) = load(game, window, scene.size, Validation::Off, serial, early)?;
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
            "pipeline_cache":stage.pipeline_cache(),
            "landscape_worker":setup.preparation.landscape_worker,
            "queue_worker":setup.preparation.direct_queue.worker,
            "device_attempts":setup.preparation.calls.attempts,
            "early_device":setup.preparation.early_device,
            "us":{
                "before_setup":opened.duration_since(start).as_micros(),
                "pre_window":window_start.duration_since(preparing).as_micros(),
                "window":opened.duration_since(window_start).as_micros(),
                "environment":setup.environment.as_micros(),
                "device_and_stage":setup.device.as_micros(),
                "platform":setup.preparation.platform.as_micros(),
                "platform_start":setup.preparation.platform_started.duration_since(start).as_micros(),
                "platform_wait":setup.preparation.platform_wait.as_micros(),
                "validation":setup.preparation.calls.validation.as_micros(),
                "dxgi_factory":setup.preparation.calls.factory.as_micros(),
                "adapter_selection":setup.preparation.calls.adapters.as_micros(),
                "d3d12_create_device":setup.preparation.calls.create.as_micros(),
                "create_command_queue":setup.preparation.direct_queue.create.as_micros(),
                "queue_wait":setup.preparation.direct_queue.wait.as_micros(),
                "pipelines":setup.preparation.pipelines.as_micros(),
                "scene_pipeline":setup.preparation.scene_pipeline.as_micros(),
                "pipeline_owner":setup.preparation.pipeline_owner.as_micros(),
                "pipeline_wait":setup.preparation.pipeline_wait.as_micros(),
                "resources":setup.preparation.resources.as_micros(),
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
        draw: Some(|event: &ActiveEventLoop| {
            let attr = Window::default_attributes()
                .with_visible(false)
                .with_active(false)
                .with_inner_size(PhysicalSize::new(w, h));
            draw(Some(Arc::new(event.create_window(attr)?)))
        }),
        result: None,
    };
    EventLoop::new()?.run_app(&mut probe)?;
    probe.result.context("No hidden presentation")?
}

struct Hidden<F> {
    draw: Option<F>,
    result: Option<Result<Value>>,
}

impl<F: FnOnce(&ActiveEventLoop) -> Result<Value>> ApplicationHandler for Hidden<F> {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if let Some(draw) = self.draw.take() {
            self.result = Some(draw(event));
        }
        event.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_playback_and_automatic_graphics_probes_request_a_device() {
        for op in ["watch", "play"] {
            assert!(eager(op, &[]));
        }
        for op in [
            "plan",
            "inspect",
            "verify",
            "smoke",
            "play-smoke",
            "entry",
            "host",
            "join",
        ] {
            assert!(!eager(op, &[]), "{op}");
        }
        assert!(!eager("startup", &["cpu".into()]));
        for mode in ["frame", "present"] {
            assert!(eager("startup", &[mode.into()]));
            for flag in ["--serial", "--late-device"] {
                assert!(!eager("startup", &[mode.into(), flag.into()]));
            }
        }
    }
}
