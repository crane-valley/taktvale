use crate::vector::{V, X, Y, Z};
use std::sync::LazyLock;

#[path = "../../src/expedition/shapes.rs"]
mod shapes;
pub use shapes::Noise;

pub const STONE: f32 = 0.;
pub const TURF: f32 = 1.;
pub const WATER: f32 = 2.;
pub const GLOW: f32 = 3.;
pub const PLANT: f32 = 4.;
pub const GOLD: f32 = 6.;
pub const WOOD: f32 = 7.;
pub const CLOTH: f32 = 8.;

#[derive(Default)]
pub struct Mesh {
    pub data: Vec<u8>,
}

impl V {
    pub fn offset(self, yaw: f32) -> Self {
        let (s, c) = yaw.sin_cos();
        V(c * self.0 + s * self.2, self.1, -s * self.0 + c * self.2)
    }
    pub fn rgb(hex: u32) -> Self {
        static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
            std::array::from_fn(|x| {
                let s = x as f32 / 255.;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            })
        });
        let channel = |x: u32| LINEAR[(x & 255) as usize];
        V(channel(hex >> 16), channel(hex >> 8), channel(hex))
    }
}
