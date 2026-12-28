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
}

#[cfg(test)]
mod tests;
