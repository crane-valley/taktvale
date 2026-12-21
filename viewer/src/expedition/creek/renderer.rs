//! Select a forest client once per run. The reference paths retain their own device.
#[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
use crate::gpu::woodland::direct;
use crate::{
    gpu::{Frame, Gpu, backend, timing},
    mesh::Mesh,
    shell::{DisplayDevice, Playback},
};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::{sync::Arc, time::Instant};
use winit::window::Window;

pub(super) struct Selection {
    pub reference: backend::Selection,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub native: Option<taktvale_d3d12::Validation>,
}
impl Selection {
    pub fn parse(name: Option<&str>, dxc: Option<&str>, validation: Option<&str>) -> Result<Self> {
        if name == Some("native") {
            ensure!(
                dxc.is_none(),
                "Native shaders use the build-time SDK. Remove --dxc"
            );
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            {
                use taktvale_d3d12::Validation;
                let mode = match validation {
                    None => Validation::Off,
                    Some("debug") => Validation::Debug,
                    Some("gpu") => Validation::Gpu,
                    _ => anyhow::bail!("Choose --validation debug or gpu"),
                };
                return Ok(Self {
                    reference: Default::default(),
                    native: Some(mode),
                });
            }
            #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
            anyhow::bail!("Native D3D12 needs Windows x64 and --features native-forest");
        }
        ensure!(
            validation.is_none(),
            "--validation requires --backend native"
        );
        Ok(Self {
            reference: backend::Selection::parse(name, dxc)?,
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            native: None,
        })
    }
}

pub(super) enum Client {
    Reference(Box<Gpu>, Option<wgpu::TextureView>),
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    Native(Box<direct::Device>),
}

impl Client {
    pub(super) fn camera(mesh: &Mesh, size: [u32; 2], benchmark: bool) -> Result<Self> {
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        if let Some(mode) = mesh.creek_native {
            return Ok(Self::Native(Box::new(direct::Device::new(
                None, size, mesh, mode,
            )?)));
        }
        let gpu = pollster::block_on(Gpu::camera(mesh, size))?;
        let target = benchmark.then(|| gpu.benchmark_target());
        Ok(Self::Reference(Box::new(gpu), target))
    }
    pub(super) fn render_and_wait(&self, frame: &Frame<'_>) -> Result<()> {
        match self {
            Self::Reference(gpu, Some(target)) => gpu.render_and_wait(frame, target),
            Self::Reference(_, None) => anyhow::bail!("Missing forest benchmark target"),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.render_and_wait(frame),
        }
    }
    pub(super) fn name(&self) -> &str {
        match self {
            Self::Reference(gpu, _) => &gpu.info.name,
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.name(),
        }
    }
    pub(super) fn aspect(&self) -> f32 {
        match self {
            Self::Reference(gpu, _) => gpu.aspect(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.aspect(),
        }
    }
    pub(super) fn page_stats(&self) -> Value {
        match self {
            Self::Reference(gpu, _) => gpu.page_stats(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.page_stats(),
        }
    }
    pub(super) fn pixels(&self, frame: &Frame<'_>) -> Result<Vec<u8>> {
        match self {
            Self::Reference(gpu, _) => gpu.pixels(frame),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.pixels(frame),
        }
    }
    pub(super) fn present_with_detail(&self, frame: &Frame<'_>, settle: bool) -> Result<bool> {
        match self {
            Self::Reference(gpu, _) => gpu.present_with_detail(frame, settle),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.present_with_detail(frame, settle),
        }
    }
    pub(super) fn comparison(&self) -> Value {
        match self {
            Self::Reference(gpu, _) => gpu.comparison(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.comparison(),
        }
    }
}

impl DisplayDevice for Client {
    fn open(window: Arc<Window>, mesh: &Mesh) -> Result<Self> {
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        if let Some(mode) = mesh.creek_native {
            let s = window.inner_size();
            let size = [s.width.max(1), s.height.max(1)];
            return Ok(Self::Native(Box::new(direct::Device::new(
                Some(window),
                size,
                mesh,
                mode,
            )?)));
        }
        Ok(Self::Reference(
            Box::new(<Gpu as DisplayDevice>::open(window, mesh)?),
            None,
        ))
    }
    fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        match self {
            Self::Reference(gpu, _) => {
                gpu.resize(w, h);
                Ok(())
            }
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.resize(w, h),
        }
    }
    fn set_light(&mut self, light: u8) {
        match self {
            Self::Reference(gpu, _) => gpu.set_light(light),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.set_light(light),
        }
    }
    fn cycle_bounces(&mut self) -> String {
        match self {
            Self::Reference(gpu, _) => gpu.cycle_bounces(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.cycle_bounces(),
        }
    }
    fn cycle_reflections(&mut self) -> String {
        match self {
            Self::Reference(gpu, _) => gpu.cycle_reflections(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.cycle_reflections(),
        }
    }
    fn cycle_levels(&mut self) -> String {
        match self {
            Self::Reference(gpu, _) => gpu.cycle_levels(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.cycle_levels(),
        }
    }
    fn cycle_post(&mut self) -> String {
        match self {
            Self::Reference(gpu, _) => gpu.cycle_post(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.cycle_post(),
        }
    }
    fn cycle_light(&mut self, indirect: bool) -> String {
        match self {
            Self::Reference(gpu, _) => gpu.cycle_light(indirect),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.cycle_light(indirect),
        }
    }
}

pub(super) enum Recorder {
    Reference(Box<timing::Recorder>),
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    Native(Box<direct::Profile>),
}
impl Recorder {
    pub(super) fn new(client: &Client, request: timing::Request, path: timing::Path) -> Self {
        match client {
            Client::Reference(gpu, _) => {
                Self::Reference(Box::new(timing::Recorder::new(gpu, request, path)))
            }
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Client::Native(_) => Self::Native(Box::new(direct::Profile::new(request, path))),
        }
    }
    pub(super) fn done(&self) -> bool {
        match self {
            Self::Reference(r) => r.done(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(r) => r.done(),
        }
    }
    pub(super) fn draw(
        &mut self,
        client: &Client,
        frame: &Frame<'_>,
        tick: u32,
        start: Instant,
        playback: Option<Playback>,
    ) -> Result<bool> {
        match (self, client) {
            (Self::Reference(r), Client::Reference(gpu, target)) => {
                r.draw(gpu, frame, tick, start, target.as_ref(), playback)
            }
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            (Self::Native(r), Client::Native(gpu)) => r.draw(gpu, frame, tick, start, playback),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            _ => anyhow::bail!("Renderer changed during capture"),
        }
    }
    pub(super) fn finish(self, client: &Client) -> Result<Value> {
        match (self, client) {
            (Self::Reference(r), Client::Reference(gpu, _)) => r.finish(gpu),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            (Self::Native(r), Client::Native(gpu)) => r.finish(gpu),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            _ => anyhow::bail!("Renderer changed during capture"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_cannot_silently_use_another_renderer() {
        assert!(Selection::parse(None, None, Some("debug")).is_err());
        assert!(Selection::parse(Some("native"), Some("dxc"), None).is_err());
        assert!(Selection::parse(Some("native"), None, Some("unknown")).is_err());
        let selected = Selection::parse(Some("native"), None, None);
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        assert_eq!(
            selected.unwrap().native,
            Some(taktvale_d3d12::Validation::Off)
        );
        #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
        assert!(selected.is_err());
    }
}
