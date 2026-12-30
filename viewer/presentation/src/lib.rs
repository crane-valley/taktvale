//! CPU view data shared by the native players.
//! The caller owns the simulation, device, assets and camera policy.

#[path = "../../src/expedition/actor_pose.rs"]
pub mod actors;
#[path = "../../src/expedition/wilds/land/basin.rs"]
pub mod basin;
#[cfg(feature = "gltf")]
pub mod gltf;
#[path = "../../src/expedition/math.rs"]
pub mod math;
pub mod meadow;
pub mod mesh;
pub mod overlay;
#[path = "../../src/expedition/particles/source.rs"]
pub mod particles;
#[path = "../../src/parts.rs"]
mod parts;
pub mod rig;
#[path = "../../../action/src/space3/units.rs"]
pub mod space3;
#[path = "../../src/vector.rs"]
mod vector;
#[path = "../../src/expedition/wind/field.rs"]
pub mod wind;

impl math::V {
    /// Decode an sRGB 0xRRGGBB swatch to linear light. The high byte is ignored.
    /// Use [Self::rgb] for already linear bytes.
    pub fn srgb(hex: u32) -> Self {
        let [_, r, g, b] = hex.to_be_bytes();
        let [r, g, b] = [r, g, b].map(|byte| {
            let s = f32::from(byte) / 255.;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        });
        Self(r, g, b)
    }

    /// Clamp and round to the normalized 0xRRGGBB bytes taken by mesh helpers.
    /// This preserves the current colour space.
    pub fn to_rgb8(self) -> u32 {
        let [r, g, b] = self.array().map(|c| (c * 255.).round() as u8);
        u32::from_be_bytes([0, r, g, b])
    }
}

impl math::Lens {
    /// Row vectors for the stage shaders. Clip depth runs from zero to one.
    pub fn clip(self) -> [[f32; 4]; 4] {
        let row = |v: math::V, depth: f32| [v.0, v.1, v.2, depth - v.dot(self.eye)];
        let z = Self::FAR / (Self::FAR - Self::NEAR);
        [
            row(self.right * (self.focal / self.aspect), 0.),
            row(self.up * self.focal, 0.),
            row(self.forward * z, -Self::NEAR * z),
            row(self.forward, 0.),
        ]
    }
    pub fn ray(self, (x, y): (f32, f32)) -> math::V {
        let across = self.right * ((x * 2. - 1.) * self.aspect / self.focal);
        let above = self.up * ((1. - y * 2.) / self.focal);
        (self.forward + across + above).unit()
    }
}

#[cfg(test)]
mod tests;
