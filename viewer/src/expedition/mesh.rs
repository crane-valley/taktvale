use crate::math::V;

#[path = "mesh_geometry.rs"]
mod geometry;
pub use geometry::*;

#[derive(Default)]
pub struct Mesh {
    #[cfg(feature = "fir-creek")]
    pub creek: Option<std::sync::Arc<crate::creek::Site>>,
    #[cfg(feature = "fir-creek")]
    pub creek_focus: [f32; 2],
    #[cfg(feature = "fir-creek")]
    pub creek_timestamps: bool,
    #[cfg(feature = "fir-creek")]
    #[cfg(not(fir_creek_standalone))]
    pub creek_backend: crate::gpu::backend::Selection,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_native: Option<taktvale_d3d12::Validation>,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_device: Option<std::sync::Arc<taktvale_d3d12::forest::DeviceStart>>,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_temporal: bool,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_streaming: bool,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_initial_eye: V,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_indirect: bool,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_split_particles: bool,
    #[cfg(not(fir_creek_standalone))]
    pub build: Option<Box<crate::stream::Build>>,
    #[cfg(not(fir_creek_standalone))]
    pub archive: Option<Box<crate::stream::Archive>>,
    pub data: Vec<u8>,
    pub forest: bool,
    #[cfg(not(fir_creek_standalone))]
    pub bed: Option<Box<crate::cover::Bed>>,
    pub plants: Vec<crate::forest::Plant>,
    pub sources: Vec<crate::particles::Source>,
    pub gusts: Vec<crate::wind::Gust>,
    #[cfg(not(fir_creek_standalone))]
    pub pages: Vec<std::sync::Arc<crate::gpu::pages::Page>>,
    #[cfg(not(fir_creek_standalone))]
    pub ahead: Vec<std::sync::Arc<crate::gpu::pages::Page>>,
    pub retained: Option<std::sync::Arc<Vec<u8>>>,
    #[cfg(not(fir_creek_standalone))]
    pub draws: Vec<crate::rig::Draw>,
    pub lights: Vec<crate::lighting::Lamp>,
    pub feet: Vec<(V, f32)>,
    pub cutaway: bool,
    pub pond: Option<f32>,
}

impl Mesh {
    pub fn count(&self) -> u32 {
        ((self.data.len() + self.retained.as_ref().map_or(0, |v| v.len())) / 40) as u32
    }
}
