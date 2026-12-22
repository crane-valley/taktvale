use crate::math::*;
use std::f32::consts::TAU;

pub const STONE: f32 = 0.;
pub const TURF: f32 = 1.;
pub const WATER: f32 = 2.;
pub const GLOW: f32 = 3.;
pub const PLANT: f32 = 4.;
pub const WIRE: f32 = 5.;
pub const GOLD: f32 = 6.;
pub const WOOD: f32 = 7.;
pub const CLOTH: f32 = 8.;
pub const PATH: f32 = 10.;

#[path = "shapes.rs"]
mod shapes;
pub use shapes::Noise;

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
    pub(crate) fn offset_actors(&mut self, delta: V) {
        for v in self.data.as_chunks_mut::<40>().0 {
            for (k, x) in delta.array().into_iter().enumerate() {
                let bytes = &mut v[k * 4..k * 4 + 4];
                let p = f32::from_ne_bytes((&*bytes).try_into().unwrap());
                bytes.copy_from_slice(&(p + x).to_ne_bytes());
            }
        }
        #[cfg(not(fir_creek_standalone))]
        for draw in &mut self.draws {
            draw.translate(delta);
        }
        for source in &mut self.sources {
            source.at = source.at + delta;
        }
        for gust in &mut self.gusts {
            gust.at = gust.at + delta;
        }
        for light in &mut self.lights {
            light.at = light.at + delta;
        }
        for (at, _) in &mut self.feet {
            *at = *at + delta;
        }
    }
    pub fn light(&mut self, at: V, radius: f32, colour: u32, intensity: f32) {
        self.firelight(at, radius, colour, intensity, 0.);
    }
    pub fn firelight(&mut self, at: V, radius: f32, colour: u32, intensity: f32, spread: f32) {
        self.lights.push(crate::lighting::Lamp {
            spread,
            at,
            radius,
            tint: V::rgb(colour),
            intensity,
        });
    }
    pub fn count(&self) -> u32 {
        ((self.data.len() + self.retained.as_ref().map_or(0, |v| v.len())) / 40) as u32
    }
    pub fn sky(&mut self) {
        for p in [V(-1., -1., 0.), V(3., -1., 0.), V(-1., 3., 0.)] {
            self.vertex(p, Y, Y, 20.);
        }
    }
    pub fn halo(&mut self, p: V, a: V, b: V, r: f32, c: u32, m: f32) {
        let dir = |i: usize| {
            let (s, t) = (TAU * i as f32 / 32.).sin_cos();
            a * s + b * t
        };
        for i in 0..32 {
            let (u, v) = (dir(i), dir(i + 1));
            self.quad(
                [
                    p + u * (r - 0.019),
                    p + v * (r - 0.019),
                    p + v * (r + 0.019),
                    p + u * (r + 0.019),
                ],
                Y,
                c,
                m,
            );
        }
    }

    pub fn outline(&mut self, lo: V, hi: V, c: u32, r: f32) {
        for (u, v, w) in [
            (X * (hi.0 - lo.0), Y * (hi.1 - lo.1), Z * (hi.2 - lo.2)),
            (Y * (hi.1 - lo.1), Z * (hi.2 - lo.2), X * (hi.0 - lo.0)),
            (Z * (hi.2 - lo.2), X * (hi.0 - lo.0), Y * (hi.1 - lo.1)),
        ] {
            for a in [lo, lo + v, lo + w, lo + v + w] {
                self.rod(a, a + u, r, c, WIRE);
            }
        }
    }
}
