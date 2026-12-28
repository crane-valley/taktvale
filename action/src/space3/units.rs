//! Grid and geometry shared by simulation and presentation.
use serde::{Deserialize, Serialize};

pub const METRE: i64 = 4096;
pub const REGION: i64 = 64 * METRE;
pub const RADIUS: i64 = 1536;
pub const HEIGHT: i64 = 7168;
pub type Point = [i64; 3];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solid {
    pub id: u32,
    pub min: Point,
    pub max: Point,
}
