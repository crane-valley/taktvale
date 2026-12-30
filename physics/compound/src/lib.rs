//! Bone-bound, fixed-point compound collision for headless and graphical hosts.
mod asset;
mod cook;
mod coords;
mod geometry;
mod movement;
mod world;

pub use asset::*;
pub use cook::EmbeddedRig;
pub use coords::*;
pub use geometry::Bounds;
pub use movement::*;
pub use world::*;

/// One metre in the action controller's coordinate system. Positive Y is up.
pub const METRE: i64 = 4096;
pub type Point = [i64; 3];
pub type Result<T> = std::result::Result<T, String>;
pub const MAX_BYTES: usize = 131072;

/// Decode one bounded, strictly typed document, including unknown and duplicate field checks.
pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.len() > MAX_BYTES {
        return Err("document exceeds 128 KiB".into());
    }
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}
