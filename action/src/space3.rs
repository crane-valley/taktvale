//! Integer, axis-swept upright capsules against static boxes.
use serde::{Deserialize, Serialize};

pub const METRE: i64 = 4096;
pub const REGION: i64 = 64 * METRE;
pub const RADIUS: i64 = 1536;
pub const HEIGHT: i64 = 7168;
pub const STEP: i64 = 1280;
pub const MAX_GROUNDED_TRAVEL: i64 = 384;
pub const MAX_BOXES: usize = 128;
pub const LIMIT: i64 = REGION * (1_i64 << 31);
pub type Point = [i64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Position {
    region: [i32; 3],
    local: [u32; 3],
}

/// Signed displacement in 1/4096 m units. Only the translated point must fit
/// the world, so an axis can be wider than the absolute coordinate range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Displacement(pub [i64; 3]);

/// Signed position relative to a simulation anchor, in the same grid units.
/// Individual simulations may impose tighter limits than the integer range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalPosition(pub [i32; 3]);

/// Fixed origin for a bounded simulation. A camera move leaves it intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldAnchor {
    origin: Position,
}

impl WorldAnchor {
    pub fn new(origin: Position) -> Self {
        Self { origin }
    }

    pub fn origin(self) -> Position {
        self.origin
    }

    pub fn world_position(self, local: LocalPosition) -> Result<Position, Error> {
        self.origin
            .checked_offset(Displacement(local.0.map(i64::from)))
    }

    /// Returns None when any axis lies outside the signed local range.
    pub fn local_position(self, world: Position) -> Option<LocalPosition> {
        let [x, y, z] = world.delta_from(self.origin).0;
        Some(LocalPosition([
            x.try_into().ok()?,
            y.try_into().ok()?,
            z.try_into().ok()?,
        ]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorldTick(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalTick(pub u32);

/// One uninterrupted sequence of input ticks at the world rate. Each input
/// advances the boundary by one. A pause has no corresponding local update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickSpan {
    first_world: WorldTick,
    first_local: LocalTick,
    end_local: LocalTick,
}

impl TickSpan {
    /// Map a nonempty half-open interval. The final state boundary must fit
    /// both clocks, including the transition after the last input.
    pub fn new(first_world: WorldTick, inputs: std::ops::Range<LocalTick>) -> Option<Self> {
        if inputs.is_empty() {
            return None;
        }
        let first_local = inputs.start;
        let end_local = inputs.end;
        first_world
            .0
            .checked_add(u64::from(end_local.0 - first_local.0))?;
        Some(Self {
            first_world,
            first_local,
            end_local,
        })
    }

    pub fn first_world(self) -> WorldTick {
        self.first_world
    }

    pub fn local_inputs(self) -> std::ops::Range<LocalTick> {
        self.first_local..self.end_local
    }

    /// World boundary after the last input, excluded from this span.
    pub fn end_world(self) -> WorldTick {
        WorldTick(self.first_world.0 + u64::from(self.end_local.0 - self.first_local.0))
    }

    /// Continue with the next local input, allowing a gap in world time.
    pub fn resume_at(self, first_world: WorldTick, end_local: LocalTick) -> Option<Self> {
        if first_world < self.end_world() {
            return None;
        }
        Self::new(first_world, self.end_local..end_local)
    }

    pub fn world_tick(self, local: LocalTick) -> Option<WorldTick> {
        (self.first_local..self.end_local)
            .contains(&local)
            .then(|| WorldTick(self.first_world.0 + u64::from(local.0 - self.first_local.0)))
    }

    pub fn local_tick(self, world: WorldTick) -> Option<LocalTick> {
        let offset = u32::try_from(world.0.checked_sub(self.first_world.0)?).ok()?;
        let local = LocalTick(self.first_local.0.checked_add(offset)?);
        (local < self.end_local).then_some(local)
    }
}

impl Position {
    pub fn new(point: Point) -> Result<Self, Error> {
        if point.iter().any(|a| !(-LIMIT..LIMIT).contains(a)) {
            return Err(Error::RegionOverflow);
        }
        Ok(Self {
            region: point.map(|v| v.div_euclid(REGION) as i32),
            local: point.map(|v| v.rem_euclid(REGION) as u32),
        })
    }

    /// Validate a stored region and its nonnegative remainders. Moving across
    /// a region boundary is an explicit offset operation, never a decode side effect.
    pub fn from_parts(region: [i32; 3], local: [u32; 3]) -> Result<Self, Error> {
        if local.iter().any(|&v| i64::from(v) >= REGION) {
            return Err(Error::RegionOverflow);
        }
        Ok(Self { region, local })
    }

    pub fn world(self) -> Point {
        std::array::from_fn(|i| i64::from(self.region[i]) * REGION + i64::from(self.local[i]))
    }

    /// Signed displacement from an origin in lattice units. Subtract here before
    /// narrowing the result for a camera or a bounded simulation.
    pub fn delta_from(self, origin: Self) -> Displacement {
        let point = self.world();
        let base = origin.world();
        Displacement(std::array::from_fn(|i| point[i] - base[i]))
    }

    /// Apply an arbitrary displacement without wrapping or clipping at either limit.
    pub fn checked_offset(self, delta: Displacement) -> Result<Self, Error> {
        let mut point = self.world();
        for (value, step) in point.iter_mut().zip(delta.0) {
            *value = value.checked_add(step).ok_or(Error::RegionOverflow)?;
        }
        Self::new(point)
    }

    /// Exact squared distance in lattice units. Each axis spans less than 2^50
    /// units, so even the three-axis diagonal fits in 102 bits.
    pub fn distance_squared(self, other: Self) -> u128 {
        self.delta_from(other)
            .0
            .into_iter()
            .map(|d| u128::from(d.unsigned_abs()).pow(2))
            .sum()
    }

    pub fn region(self) -> [i32; 3] {
        self.region
    }
    pub fn local(self) -> [u32; 3] {
        self.local
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    RegionOverflow,
    InvalidBox,
    DuplicateId,
    TooManyBoxes,
    InitialOverlap,
    InvalidInput,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroundedError {
    Geometry(Error),
    UnsupportedStart,
    UnsupportedEnd,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solid {
    pub id: u32,
    pub min: Point,
    pub max: Point,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub x: i8,
    pub z: i8,
    pub jump: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Body {
    feet: Position,
    vertical: i64,
    support: Option<u32>,
}

impl Body {
    pub fn feet(self) -> Position {
        self.feet
    }
    pub fn support(self) -> Option<u32> {
        self.support
    }
    pub fn vertical(self) -> i64 {
        self.vertical
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Contact {
    pub solid: u32,
    pub axis: Axis,
    pub requested: i64,
    pub moved: i64,
    pub at: Point,
    pub step_up: i64,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Space {
    solids: Vec<Solid>,
}

struct Sweep<'a> {
    moved: i64,
    hit: Option<&'a Solid>,
}

fn interval(s: &Solid, axis: usize) -> (i64, i64) {
    if axis == 1 {
        (s.min[1] - (HEIGHT - RADIUS), s.max[1] - RADIUS)
    } else {
        (s.min[axis], s.max[axis])
    }
}

// For fixed orthogonal coordinates, only this open interval penetrates the box.
fn forbidden(s: &Solid, point: Point, axis: usize) -> Option<(i64, i64)> {
    let mut remaining = RADIUS * RADIUS;
    for (i, p) in point.into_iter().enumerate() {
        if axis == i {
            continue;
        }
        let (lo, hi) = interval(s, i);
        let d = (p - p.clamp(lo, hi)).abs();
        if d >= RADIUS {
            return None;
        }
        remaining -= d * d;
    }
    if remaining <= 0 {
        return None;
    }
    let margin = 1 + (remaining - 1).isqrt();
    let (lo, hi) = interval(s, axis);
    Some((lo - margin, hi + margin))
}

impl Space {
    pub fn new(mut solids: Vec<Solid>) -> Result<Self, Error> {
        if solids.len() > MAX_BOXES {
            return Err(Error::TooManyBoxes);
        }
        for s in &solids {
            Position::new(s.min)?;
            Position::new(s.max)?;
            if s.id == 0 || (0..3).any(|i| s.min[i] >= s.max[i]) {
                return Err(Error::InvalidBox);
            }
        }
        solids.sort_unstable_by_key(|s| s.id);
        if solids.windows(2).any(|w| w[0].id == w[1].id) {
            return Err(Error::DuplicateId);
        }
        Ok(Self { solids })
    }

    pub fn solids(&self) -> &[Solid] {
        &self.solids
    }

    fn clear(&self, p: Point) -> bool {
        self.solids
            .iter()
            .all(|s| forbidden(s, p, 1).is_none_or(|(lo, hi)| p[1] <= lo || p[1] >= hi))
    }

    fn sweep(&self, p: Point, axis: usize, amount: i64) -> Sweep<'_> {
        let mut result = Sweep {
            moved: amount,
            hit: None,
        };
        for s in &self.solids {
            let Some((lo, hi)) = forbidden(s, p, axis) else {
                continue;
            };
            let start = p[axis];
            // Sorted IDs win exact ties because only a strictly nearer stop replaces the hit.
            if start <= lo && start + result.moved > lo {
                result = Sweep {
                    moved: lo - start,
                    hit: Some(s),
                };
            } else if start >= hi && start + result.moved < hi {
                result = Sweep {
                    moved: hi - start,
                    hit: Some(s),
                };
            }
        }
        result
    }

    fn support(&self, p: Point) -> Option<u32> {
        self.sweep(p, 1, -1).hit.map(|s| s.id)
    }

    pub fn spawn(&self, p: Point) -> Result<Body, Error> {
        let feet = Position::new(p)?;
        if !self.clear(p) {
            return Err(Error::InitialOverlap);
        }
        Ok(Body {
            feet,
            vertical: 0,
            support: self.support(p),
        })
    }

    /// Apply a second, dynamic obstacle to an already integrated arena move.
    pub(crate) fn after_obstacle(&self, intended: Body, feet: Point) -> Result<Body, Error> {
        if feet == intended.feet.world() {
            return Ok(intended);
        }
        let mut body = self.spawn(feet)?;
        if feet[1] == intended.feet.world()[1] {
            body.vertical = intended.vertical;
        }
        Ok(body)
    }

    /// Sweep one horizontal axis by a signed distance for this tick.
    /// A collision can shorten the move. Both the start and the resulting
    /// pose must be supported in this space. Navigation certifies support
    /// between them. The returned body has zero vertical velocity.
    pub fn advance_grounded(
        &self,
        body: Body,
        axis: Axis,
        amount: i64,
    ) -> Result<(Body, Vec<Contact>), GroundedError> {
        let axis = match axis {
            Axis::X => 0,
            Axis::Y => return Err(GroundedError::Geometry(Error::InvalidInput)),
            Axis::Z => 2,
        };
        if !(-MAX_GROUNDED_TRAVEL..=MAX_GROUNDED_TRAVEL).contains(&amount) {
            return Err(GroundedError::Geometry(Error::InvalidInput));
        }

        let mut p = body.feet.world();
        if !self.clear(p) {
            return Err(GroundedError::Geometry(Error::InitialOverlap));
        }
        self.support(p).ok_or(GroundedError::UnsupportedStart)?;
        let mut contacts = Vec::new();
        self.sweep(p, axis, amount)
            .apply(&mut p, axis, amount, &mut contacts);
        let feet = Position::new(p).map_err(GroundedError::Geometry)?;
        let support = self.support(p).ok_or(GroundedError::UnsupportedEnd)?;
        Ok((
            Body {
                feet,
                support: Some(support),
                vertical: 0,
            },
            contacts,
        ))
    }

    /// The source pose stays untouched on failure, including world boundary overflow.
    pub fn advance(&self, body: Body, input: Input) -> Result<(Body, Vec<Contact>), Error> {
        if !(-1..=1).contains(&input.x) || !(-1..=1).contains(&input.z) {
            return Err(Error::InvalidInput);
        }
        let mut p = body.feet.world();
        if !self.clear(p) {
            return Err(Error::InitialOverlap);
        }
        let grounded = self.support(p).is_some();
        let jumping = grounded && input.jump;
        let mut vertical = if jumping {
            640
        } else {
            (body.vertical - 32).max(-2048)
        };
        let speed = if input.x != 0 && input.z != 0 {
            271
        } else {
            MAX_GROUNDED_TRAVEL
        };
        let mut contacts = Vec::new();
        let mut can_step = grounded && !jumping;
        for (axis, dir) in [(0, input.x), (2, input.z)] {
            if dir == 0 {
                continue;
            }
            let amount = i64::from(dir) * speed;
            let first = self.sweep(p, axis, amount);
            if let Some(obstacle) = first.hit {
                let rise = obstacle.max[1] - p[1];
                if can_step && (1..=STEP).contains(&rise) && self.sweep(p, 1, rise).hit.is_none() {
                    let mut lifted = p;
                    lifted[1] += rise;
                    let across = self.sweep(lifted, axis, amount);
                    if across.moved.abs() > first.moved.abs() {
                        can_step = false;
                        Position::new(lifted)?;
                        let mut at = p;
                        at[axis] += first.moved;
                        contacts.push(Contact {
                            solid: obstacle.id,
                            axis: if axis == 0 { Axis::X } else { Axis::Z },
                            requested: amount,
                            moved: first.moved,
                            at,
                            step_up: rise,
                        });
                        p = lifted;
                        across.apply(&mut p, axis, amount, &mut contacts);
                        p[1] += self.sweep(p, 1, -rise).moved;
                        continue;
                    }
                }
            }
            first.apply(&mut p, axis, amount, &mut contacts);
        }
        let y = self.sweep(p, 1, vertical);
        y.apply(&mut p, 1, vertical, &mut contacts);
        let support = self.support(p);
        if y.hit.is_some() || (vertical < 0 && support.is_some()) {
            vertical = 0;
        }
        let feet = Position::new(p)?;
        Ok((
            Body {
                feet,
                vertical,
                support,
            },
            contacts,
        ))
    }
}

impl Sweep<'_> {
    fn apply(&self, p: &mut Point, axis: usize, amount: i64, contacts: &mut Vec<Contact>) {
        p[axis] += self.moved;
        if let Some(hit) = self.hit {
            contacts.push(Contact {
                solid: hit.id,
                axis: [Axis::X, Axis::Y, Axis::Z][axis],
                requested: amount,
                moved: self.moved,
                at: *p,
                step_up: 0,
            });
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod grounded_tests;
