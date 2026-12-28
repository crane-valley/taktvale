//! Single-frame startup comparison for native stage players.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Instant};
use taktvale_d3d12::{
    Adapter, Options, Presentation, Validation,
    stage::{DeviceStart, Preparation, Stage},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

fn eligible(options: Options, late: bool) -> bool {
    !late && options.adapter == Adapter::Hardware && options.validation == Validation::Off
}

pub fn begin(options: Options, late: bool) -> Option<DeviceStart> {
    if eligible(options, late) {
        DeviceStart::begin()
    } else {
        None
    }
}

pub struct Probe {
    start: Instant,
    pub present: bool,
    pub late: bool,
}

impl Probe {
    pub fn parse(args: &[String]) -> Result<(Self, &[String])> {
        let start = Instant::now();
        let (mode, rest) = args
            .split_first()
            .context("Expected startup frame|present")?;
        let present = match mode.as_str() {
            "frame" => false,
            "present" => true,
            _ => bail!("Expected startup frame|present"),
        };
        let late = rest.first().is_some_and(|flag| flag == "--late-device");
        Ok((
            Self {
                start,
                present,
                late,
            },
            &rest[usize::from(late)..],
        ))
    }

    pub fn run(
        self,
        size: [u32; 2],
        draw: impl FnOnce(Option<Arc<Window>>, Clock) -> Result<(Value, Value)>,
    ) -> Result<Value> {
        let before_window = Instant::now();
        let sample = |window| {
            let clock = Clock {
                start: self.start,
                before_window,
                opened: Instant::now(),
            };
            let (state, render) = draw(window, clock)?;
            Ok(json!({
                "ok":true, "version":1, "size":size, "late_device":self.late,
                "mode":if self.present { "present" } else { "frame" },
                "state":state, "render":render,
            }))
        };
        if !self.present {
            return sample(None);
        }
        let [w, h] = size;
        let mut probe = Hidden {
            draw: Some(|event: &ActiveEventLoop| {
                let attr = Window::default_attributes()
                    .with_visible(false)
                    .with_active(false)
                    .with_inner_size(PhysicalSize::new(w, h));
                sample(Some(Arc::new(event.create_window(attr)?)))
            }),
            result: None,
        };
        EventLoop::new()?.run_app(&mut probe)?;
        probe.result.context("No hidden presentation")?
    }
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

pub enum Output {
    Present(Presentation),
    Pixels(Vec<u8>),
}

pub struct Clock {
    start: Instant,
    before_window: Instant,
    opened: Instant,
}

impl Clock {
    pub fn report(self, stage: &mut Stage, setup: Preparation, output: Output) -> Result<Value> {
        let done = Instant::now();
        let (present, rgba) = match output {
            Output::Present(Presentation::Submitted) => (Some("submitted"), None),
            Output::Present(Presentation::Occluded) => (Some("occluded"), None),
            Output::Present(Presentation::Suspended) => bail!("Hidden window suspended"),
            Output::Pixels(pixels) => (None, Some(format!("{:x}", Sha256::digest(&pixels)))),
        };
        let warnings = stage.finish()?;
        ensure!(warnings == 0, "D3D12 reported {warnings} warnings");
        Ok(json!({
            "early_device":setup.early_device,"pipeline_threads":setup.pipeline_threads,
            "pipeline_cache":stage.pipeline_cache(),
            "landscape_worker":setup.landscape_worker,
            "queue_worker":setup.direct_queue.worker,
            "device_attempts":setup.calls.attempts,"renderer":stage.info()?,"warnings":warnings,
            "present":present,"rgba_sha256":rgba,
            "us":{
                "pre_window":self.before_window.duration_since(self.start).as_micros(),
                "window":self.opened.duration_since(self.before_window).as_micros(),
                "platform_start":setup.platform_started.duration_since(self.start).as_micros(),
                "platform":setup.platform.as_micros(),
                "platform_wait":setup.platform_wait.as_micros(),
                "validation":setup.calls.validation.as_micros(),
                "dxgi_factory":setup.calls.factory.as_micros(),
                "adapter_selection":setup.calls.adapters.as_micros(),
                "d3d12_create_device":setup.calls.create.as_micros(),
                "create_command_queue":setup.direct_queue.create.as_micros(),
                "queue_wait":setup.direct_queue.wait.as_micros(),
                "pipelines":setup.pipelines.as_micros(),
                "scene_pipeline":setup.scene_pipeline.as_micros(),
                "pipeline_owner":setup.pipeline_owner.as_micros(),
                "pipeline_wait":setup.pipeline_wait.as_micros(),
                "resources":setup.resources.as_micros(),
                "through_first_frame":done.duration_since(self.start).as_micros(),
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_devices_stay_on_demand() {
        let mut options = Options::default();
        assert!(eligible(options, false));
        assert!(!eligible(options, true));
        options.adapter = Adapter::Warp;
        assert!(!eligible(options, false));
        options.adapter = Adapter::Hardware;
        for validation in [Validation::Debug, Validation::Gpu] {
            options.validation = validation;
            assert!(!eligible(options, false));
        }
    }

    #[test]
    fn comparison_is_explicit_and_preserves_the_scene_arguments() {
        assert!(Probe::parse(&[]).is_err());
        assert!(Probe::parse(&["play".into()]).is_err());
        let args = ["present".into(), "--late-device".into(), "path".into()];
        let (probe, rest) = Probe::parse(&args).unwrap();
        assert!(probe.late && probe.present);
        assert_eq!(rest, ["path"]);
        let args = ["frame".into(), "path".into()];
        let (probe, rest) = Probe::parse(&args).unwrap();
        assert!(!probe.late && !probe.present);
        assert_eq!(rest, ["path"]);
    }
}
