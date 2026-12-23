//! Shared CPU presentation for the four-player Bellback encounter.

#[path = "../../src/expedition/actor_pose.rs"]
mod actors;
#[path = "../../src/expedition/wilds/land/basin.rs"]
pub mod basin;
pub mod battle;
#[path = "../../src/dynamics/mod.rs"]
pub mod dynamics;
pub mod journey;
pub mod landmarks;
#[path = "../../src/expedition/math.rs"]
#[allow(
    dead_code,
    reason = "The viewer still uses internal camera intersection helpers"
)]
pub mod math;
pub mod meadow;
pub mod mesh;
#[path = "../../src/expedition/particles/source.rs"]
pub mod particles;
#[path = "../../src/parts.rs"]
mod parts;
pub mod rig;
#[path = "../../src/vector.rs"]
mod vector;
#[path = "../../src/expedition/wind/field.rs"]
pub mod wind;
