//! Select a forest client once per run. The reference paths retain their own device.
#[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
use crate::gpu::woodland::direct;
#[cfg(not(fir_creek_standalone))]
use crate::gpu::{Gpu, backend};
use crate::{
    gpu::{Frame, timing},
    mesh::Mesh,
    shell::{DisplayDevice, Playback},
};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::{sync::Arc, time::Instant};
use winit::window::Window;

#[cfg_attr(fir_creek_standalone, derive(Clone))]
pub(super) struct Selection {
    pub temporal: Option<bool>,
    pub indirect: Option<bool>,
    pub split_particles: Option<bool>,
    #[cfg(not(fir_creek_standalone))]
    pub reference: backend::Selection,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub native: Option<taktvale_d3d12::Validation>,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub device: Option<Arc<taktvale_d3d12::forest::DeviceStart>>,
}
impl Selection {
    pub fn start_device(&mut self, _generates_layout: bool) {
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        {
            use taktvale_d3d12::forest::DeviceStart;
            let ticket = if _generates_layout {
                DeviceStart::during_layout(self.native)
            } else {
                DeviceStart::start(self.native)
            };
            self.device = ticket.map(Arc::new);
        }
    }

    pub fn with_particle_blend(mut self, split: Option<bool>) -> Result<Self> {
        if split == Some(true) {
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            ensure!(
                self.native.is_some(),
                "Split particle blending requires --backend native"
            );
            #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
            anyhow::bail!("Split particle blending requires native D3D12");
        }
        self.split_particles = split;
        Ok(self)
    }

    pub fn with_draws(mut self, indirect: Option<bool>) -> Result<Self> {
        if indirect == Some(true) {
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            ensure!(
                self.native.is_some(),
                "Indirect draws require --backend native"
            );
            #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
            anyhow::bail!("Indirect draws require native D3D12");
        }
        self.indirect = indirect;
        Ok(self)
    }

    pub fn with_history(mut self, enabled: Option<bool>) -> Result<Self> {
        if enabled == Some(true) {
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            ensure!(
                self.native.is_some(),
                "Wind history requires --backend native"
            );
            #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
            anyhow::bail!("Wind history requires native D3D12");
        }
        self.temporal = enabled;
        Ok(self)
    }

    pub fn parse(name: Option<&str>, dxc: Option<&str>, validation: Option<&str>) -> Result<Self> {
        #[cfg(fir_creek_standalone)]
        let name = name.or(Some("native"));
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
                    #[cfg(not(fir_creek_standalone))]
                    reference: Default::default(),
                    native: Some(mode),
                    device: None,
                    indirect: None,
                    split_particles: None,
                    temporal: None,
                });
            }
            #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
            anyhow::bail!("Native D3D12 needs Windows x64 and --features native-forest");
        }
        #[cfg(fir_creek_standalone)]
        anyhow::bail!("The standalone Fir Creek player supports only --backend native");
        #[cfg(not(fir_creek_standalone))]
        {
            ensure!(
                validation.is_none(),
                "--validation requires --backend native"
            );
            Ok(Self {
                reference: backend::Selection::parse(name, dxc)?,
                indirect: None,
                split_particles: None,
                temporal: None,
                #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
                native: None,
                #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
                device: None,
            })
        }
    }
}

pub(crate) enum Client {
    #[cfg(not(fir_creek_standalone))]
    Reference(Box<Gpu>, Option<wgpu::TextureView>),
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    Native(Box<direct::Device>),
}

macro_rules! dispatch {
    ($client:expr, $method:ident($($arg:expr),*)) => {
        match $client {
            #[cfg(not(fir_creek_standalone))]
            Client::Reference(gpu, _) => gpu.$method($($arg),*),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Client::Native(gpu) => gpu.$method($($arg),*),
        }
    };
}

impl Client {
    pub(super) fn reset_history(&self) {
        match self {
            #[cfg(not(fir_creek_standalone))]
            Self::Reference(..) => {}
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(device) => device.reset_history(),
        }
    }

    pub(super) fn camera(mesh: &Mesh, size: [u32; 2], _benchmark: bool) -> Result<Self> {
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        if let Some(mode) = mesh.creek_native {
            return Ok(Self::Native(Box::new(direct::Device::new(
                None, size, mesh, mode,
            )?)));
        }
        #[cfg(fir_creek_standalone)]
        anyhow::bail!("Missing native forest backend");
        #[cfg(not(fir_creek_standalone))]
        {
            let gpu = pollster::block_on(Gpu::camera(mesh, size))?;
            let target = _benchmark.then(|| gpu.benchmark_target());
            Ok(Self::Reference(Box::new(gpu), target))
        }
    }
    pub(super) fn render_and_wait(&self, frame: &Frame<'_>) -> Result<()> {
        match self {
            #[cfg(not(fir_creek_standalone))]
            Self::Reference(gpu, Some(target)) => gpu.render_and_wait(frame, target),
            #[cfg(not(fir_creek_standalone))]
            Self::Reference(_, None) => anyhow::bail!("Missing forest benchmark target"),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.render_and_wait(frame),
        }
    }
    pub(super) fn name(&self) -> &str {
        match self {
            #[cfg(not(fir_creek_standalone))]
            Self::Reference(gpu, _) => &gpu.info.name,
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.name(),
        }
    }
    pub(super) fn aspect(&self) -> f32 {
        dispatch!(self, aspect())
    }
    pub(super) fn material_load(&self) -> Option<&Value> {
        match self {
            #[cfg(not(fir_creek_standalone))]
            Self::Reference(..) => None,
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => Some(gpu.material_load()),
        }
    }
    pub(super) fn page_stats(&self) -> Value {
        dispatch!(self, page_stats())
    }
    pub(super) fn pixels(&self, frame: &Frame<'_>) -> Result<Vec<u8>> {
        dispatch!(self, pixels(frame))
    }
    pub(super) fn present_with_detail(&self, frame: &Frame<'_>, settle: bool) -> Result<bool> {
        dispatch!(self, present_with_detail(frame, settle))
    }
    pub(super) fn comparison(&self) -> Value {
        dispatch!(self, comparison())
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
        #[cfg(fir_creek_standalone)]
        anyhow::bail!("Missing native forest backend");
        #[cfg(not(fir_creek_standalone))]
        Ok(Self::Reference(
            Box::new(<Gpu as DisplayDevice>::open(window, mesh)?),
            None,
        ))
    }
    fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        match self {
            #[cfg(not(fir_creek_standalone))]
            Self::Reference(gpu, _) => {
                gpu.resize(w, h);
                Ok(())
            }
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Self::Native(gpu) => gpu.resize(w, h),
        }
    }
    fn set_light(&mut self, light: u8) {
        dispatch!(self, set_light(light))
    }
    fn cycle_bounces(&mut self) -> String {
        dispatch!(self, cycle_bounces())
    }
    fn cycle_reflections(&mut self) -> String {
        dispatch!(self, cycle_reflections())
    }
    fn cycle_levels(&mut self) -> String {
        dispatch!(self, cycle_levels())
    }
    fn cycle_post(&mut self) -> String {
        dispatch!(self, cycle_post())
    }
    fn cycle_light(&mut self, indirect: bool) -> String {
        dispatch!(self, cycle_light(indirect))
    }
}

pub(super) enum Recorder {
    #[cfg(not(fir_creek_standalone))]
    Reference(Box<timing::Recorder>),
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    Native(Box<direct::Profile>),
}
impl Recorder {
    pub(super) fn new(client: &Client, request: timing::Request, path: timing::Path) -> Self {
        match client {
            #[cfg(not(fir_creek_standalone))]
            Client::Reference(gpu, _) => {
                Self::Reference(Box::new(timing::Recorder::new(gpu, request, path)))
            }
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            Client::Native(_) => Self::Native(Box::new(direct::Profile::new(request, path))),
        }
    }
    pub(super) fn done(&self) -> bool {
        match self {
            #[cfg(not(fir_creek_standalone))]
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
            #[cfg(not(fir_creek_standalone))]
            (Self::Reference(r), Client::Reference(gpu, target)) => {
                r.draw(gpu, frame, tick, start, target.as_ref(), playback)
            }
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            (Self::Native(r), Client::Native(gpu)) => r.draw(gpu, frame, tick, start, playback),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            #[cfg(not(fir_creek_standalone))]
            _ => anyhow::bail!("Renderer changed during capture"),
        }
    }
    pub(super) fn finish(self, client: &Client) -> Result<Value> {
        match (self, client) {
            #[cfg(not(fir_creek_standalone))]
            (Self::Reference(r), Client::Reference(gpu, _)) => r.finish(gpu),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            (Self::Native(r), Client::Native(gpu)) => r.finish(gpu),
            #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
            #[cfg(not(fir_creek_standalone))]
            _ => anyhow::bail!("Renderer changed during capture"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(fir_creek_standalone)]
    #[test]
    fn standalone_defaults_to_native_and_rejects_reference_options() {
        use taktvale_d3d12::Validation;
        for (arg, expected) in [
            (None, Validation::Off),
            (Some("debug"), Validation::Debug),
            (Some("gpu"), Validation::Gpu),
        ] {
            assert_eq!(
                Selection::parse(None, None, arg).unwrap().native,
                Some(expected)
            );
        }
        for name in ["dx12", "vulkan", "auto", ""] {
            assert!(Selection::parse(Some(name), None, None).is_err());
        }
        assert!(Selection::parse(None, Some("dxc"), None).is_err());
    }

    #[test]
    fn particle_blend_does_not_switch_the_selected_renderer() {
        let base = || Selection::parse(None, None, None).unwrap();
        assert_eq!(base().split_particles, None);
        assert_eq!(
            base()
                .with_particle_blend(Some(false))
                .unwrap()
                .split_particles,
            Some(false)
        );
        #[cfg(not(fir_creek_standalone))]
        assert!(base().with_particle_blend(Some(true)).is_err());
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        assert_eq!(
            Selection::parse(Some("native"), None, None)
                .unwrap()
                .with_particle_blend(Some(true))
                .unwrap()
                .split_particles,
            Some(true)
        );
    }

    #[test]
    fn history_preserves_the_requested_renderer() {
        let base = || Selection::parse(None, None, None).unwrap();
        assert_eq!(base().temporal, None);
        assert_eq!(
            base().with_history(Some(false)).unwrap().temporal,
            Some(false)
        );
        #[cfg(not(fir_creek_standalone))]
        assert!(base().with_history(Some(true)).is_err());
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        assert_eq!(
            Selection::parse(Some("native"), None, None)
                .unwrap()
                .with_history(Some(true))
                .unwrap()
                .temporal,
            Some(true)
        );
    }

    #[test]
    fn native_cannot_silently_use_another_renderer() {
        #[cfg(not(fir_creek_standalone))]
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
