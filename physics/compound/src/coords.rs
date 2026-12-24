//! Absolute coordinates have the same bounds as action::space3::Position.
//! Floor division is important for cells immediately west or below the origin.
use crate::{Bounds, METRE, Point, Result};
use serde::{Deserialize, Serialize};
use std::array::from_fn;

pub const REGION: i64 = 64 * METRE;
pub const WORLD_LIMIT: i64 = REGION * (1_i64 << 31);
pub type Cell = [i32; 3];

/// A signed vector in grid units, independent of any region or origin.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Displacement(pub [i64; 3]);

pub(crate) fn valid(p: Point) -> bool {
    p.into_iter()
        .all(|x| (-WORLD_LIMIT..WORLD_LIMIT).contains(&x))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub region: Cell,
    pub local: [u32; 3],
}

impl Position {
    pub fn split(p: Point) -> Result<Self> {
        if !valid(p) {
            return Err("coordinate outside signed 32-bit regions".into());
        }
        Ok(Self {
            region: p.map(|x| x.div_euclid(REGION) as i32),
            local: p.map(|x| x.rem_euclid(REGION) as u32),
        })
    }
    pub fn world(self) -> Result<Point> {
        if self.local.into_iter().any(|u| i64::from(u) >= REGION) {
            return Err("non-canonical local position".into());
        }
        Ok(from_fn(|i| {
            i64::from(self.region[i]) * REGION + i64::from(self.local[i])
        }))
    }

    /// Subtract the camera or simulation origin before any conversion to floats.
    pub fn relative_to(self, origin: Self) -> Result<Displacement> {
        Ok(Displacement(crate::geometry::sub(
            self.world()?,
            origin.world()?,
        )))
    }

    /// Map a local point or a directed movement into the world without wraparound.
    pub fn translated(self, offset: Displacement) -> Result<Self> {
        let mut result = self.world()?;
        for (v, d) in result.iter_mut().zip(offset.0) {
            *v = v.checked_add(d).ok_or("coordinate addition overflow")?;
        }
        Self::split(result)
    }
}

impl Bounds {
    pub(crate) fn cell_range(&self) -> Result<[Cell; 2]> {
        let lo = Position::split(self.min)?.region;
        let hi = Position::split(self.max)?.region;
        for i in 0..3 {
            if !(0..=REGION).contains(&(self.max[i] - self.min[i])) {
                return Err("one shape or swept probe must span at most 64 m per axis".into());
            }
        }
        Ok([lo, hi])
    }

    pub(crate) fn cells(&self) -> Result<Vec<Cell>> {
        let [lo, hi] = self.cell_range()?;
        let mut cells = Vec::with_capacity(8);
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    cells.push([x, y, z]);
                }
            }
        }
        Ok(cells)
    }
}
