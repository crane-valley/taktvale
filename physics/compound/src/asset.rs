//! Authored data is independent of the mesh topology, the pose and the instance.
use crate::geometry::{Core, SIZE, add, bounded};
use crate::{Point, Result, coords};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_BODIES: usize = 64;
pub const MAX_SHAPES: usize = 128;
pub const MAX_PARTS: usize = 64;

pub(crate) fn name(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 48
        || !id.as_bytes()[0].is_ascii_lowercase()
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        Err(format!("invalid identifier {id:.48}"))
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Movement,
    Damage,
    Attack,
    Cloth,
    Ragdoll,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    #[default]
    Ignore,
    Overlap,
    Block,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Channels {
    pub movement: Response,
    pub damage: Response,
    pub attack: Response,
    pub cloth: Response,
    pub ragdoll: Response,
}
impl Channels {
    pub fn get(self, channel: Channel) -> Response {
        match channel {
            Channel::Movement => self.movement,
            Channel::Damage => self.damage,
            Channel::Attack => self.attack,
            Channel::Cloth => self.cloth,
            Channel::Ragdoll => self.ragdoll,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub id: String,
    pub friction_permille: u16,
    pub restitution_permille: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub id: String,
    pub damage_permille: u16,
    pub break_hp: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Damage {
    pub amount: u64,
    pub remaining: Option<u32>,
    pub broke: bool,
}

impl Part {
    /// Apply one admitted impact. Multiple colliders may identify the same part.
    pub fn damage(&self, remaining: Option<u32>, base: u32) -> Result<Damage> {
        match (remaining, self.break_hp) {
            (None, None) => {}
            (Some(h), Some(max)) if (1..=max).contains(&h) => {}
            _ => return Err("invalid or detached part".into()),
        }
        let amount = u64::from(base) * u64::from(self.damage_permille) / 1000;
        let remaining = remaining.map(|hp| u64::from(hp).saturating_sub(amount) as u32);
        Ok(Damage {
            amount,
            remaining,
            broke: remaining == Some(0),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Geometry {
    Sphere { radius: i64 },
    Capsule { radius: i64, half_length: i64 },
    Box { half_extents: Point },
    Convex { points: Vec<Point> },
}

/// Quaternion components in XYZW order. Scale cancels in the rotation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct Rotation(pub [i32; 4]);

impl Default for Rotation {
    fn default() -> Self {
        Self([0, 0, 0, 1])
    }
}

impl Rotation {
    fn validate(self) -> Result<()> {
        if self.0 == [0; 4] || self.0.into_iter().any(|v| v.unsigned_abs() > 32767) {
            Err("expected a nonzero XYZW rotation within +/-32767".into())
        } else {
            Ok(())
        }
    }
    pub(crate) fn equivalent(self, other: Self) -> bool {
        let a = self.0.map(i64::from);
        let b = other.0.map(i64::from);
        (0..4).all(|i| (0..4).all(|j| a[i] * b[j] == a[j] * b[i]))
    }
    fn rotate(self, point: Point) -> Point {
        let [x, y, z, w] = self.0.map(i128::from);
        let n = x * x + y * y + z * z + w * w;
        let matrix = [
            [
                n - 2 * (y * y + z * z),
                2 * (x * y - z * w),
                2 * (x * z + y * w),
            ],
            [
                2 * (x * y + z * w),
                n - 2 * (x * x + z * z),
                2 * (y * z - x * w),
            ],
            [
                2 * (x * z - y * w),
                2 * (y * z + x * w),
                n - 2 * (x * x + y * y),
            ],
        ];
        matrix.map(|row| {
            let v: i128 = row
                .into_iter()
                .zip(point)
                .map(|(k, p)| k * i128::from(p))
                .sum();
            ((v + v.signum() * (n / 2)) / n) as i64
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub id: String,
    pub part: String,
    pub material: String,
    pub channels: Channels,
    #[serde(default)]
    pub center: Point,
    #[serde(default)]
    pub rotation: Rotation,
    pub geometry: Geometry,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mass {
    pub grams: u32,
    pub center: Point,
    /// Diagonal in the bone's principal axes, in gram square centimetres.
    pub inertia_g_cm2: [u64; 3],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub id: String,
    pub bone: String,
    pub mass: Mass,
    pub shapes: Vec<Shape>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub parent: String,
    pub child: String,
    pub parent_anchor: Point,
    pub child_anchor: Point,
    pub lower_deg: [i16; 3],
    pub upper_deg: [i16; 3],
    #[serde(default)]
    pub collide: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub version: u8,
    pub model: String,
    pub materials: Vec<Material>,
    pub parts: Vec<Part>,
    pub bodies: Vec<Body>,
    #[serde(default)]
    pub joints: Vec<Joint>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bone {
    pub id: String,
    pub position: Point,
    #[serde(default)]
    pub rotation: Rotation,
}

impl Bone {
    pub(crate) fn check(&self) -> Result<()> {
        name(&self.id)?;
        self.rotation.validate()?;
        if !coords::valid(self.position) {
            return Err(format!("bone {} outside world", self.id));
        }
        Ok(())
    }
    pub(crate) fn point(&self, p: Point) -> Point {
        add(self.position, self.rotation.rotate(p))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub version: u8,
    pub model: String,
    pub bones: Vec<Bone>,
    #[serde(default)]
    pub disabled_shapes: Vec<String>,
    #[serde(default)]
    pub broken_parts: Vec<String>,
}

impl Shape {
    pub(crate) fn axis(&self, bone: &Bone, h: i64) -> [Point; 2] {
        [-h, h].map(|y| bone.point(add(self.center, self.rotation.rotate([0, y, 0]))))
    }
    pub(crate) fn core(&self, bone: &Bone) -> Result<(Core, i64)> {
        let pos = |p| bone.point(add(self.center, self.rotation.rotate(p)));
        let length = |v| (1..=SIZE).contains(&v);
        match &self.geometry {
            Geometry::Sphere { radius } if length(*radius) => {
                let p = pos([0; 3]);
                Ok((Core::sweep(p, p, [0; 3]), *radius))
            }
            Geometry::Capsule {
                radius,
                half_length,
            } if length(*radius) && length(*half_length) => {
                let [a, b] = self.axis(bone, *half_length);
                if a == b {
                    return Err("collapsed capsule".into());
                }
                Ok((Core::sweep(a, b, [0; 3]), *radius))
            }
            Geometry::Box { half_extents } if half_extents.iter().all(|n| length(*n)) => {
                let points = (0..8)
                    .map(|i| {
                        pos(std::array::from_fn(|j| {
                            if i & (1 << j) == 0 {
                                half_extents[j]
                            } else {
                                -half_extents[j]
                            }
                        }))
                    })
                    .collect();
                Ok((Core::convex(points)?, 0))
            }
            Geometry::Convex { points } if points.iter().all(|p| bounded(*p, SIZE)) => {
                Ok((Core::convex(points.iter().copied().map(pos).collect())?, 0))
            }
            _ => Err("invalid dimensions".into()),
        }
    }
}

/// Only validated, canonical assets can be posed.
#[derive(Debug)]
pub struct Rig {
    pub(crate) data: Asset,
    pub(crate) bones: BTreeSet<String>,
    pub(crate) shapes: BTreeSet<String>,
}

impl Rig {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        Self::compile(crate::decode(bytes)?)
    }
    pub fn asset(&self) -> &Asset {
        &self.data
    }
    pub fn part(&self, id: &str) -> Option<&Part> {
        self.data.parts.iter().find(|p| p.id == id)
    }
    pub fn compile(mut data: Asset) -> Result<Self> {
        name(&data.model)?;
        if data.version != 1
            || !(1..=MAX_BODIES).contains(&data.bodies.len())
            || !(1..=MAX_PARTS).contains(&data.parts.len())
            || !(1..=MAX_PARTS).contains(&data.materials.len())
            || data.joints.len() >= data.bodies.len()
        {
            return Err("invalid asset version or table size".into());
        }
        data.bodies.sort_by(|a, b| a.id.cmp(&b.id));
        data.parts.sort_by(|a, b| a.id.cmp(&b.id));
        data.materials.sort_by(|a, b| a.id.cmp(&b.id));
        data.joints.sort_by(|a, b| a.child.cmp(&b.child));
        let mut parts = BTreeSet::new();
        for p in &data.parts {
            name(&p.id)?;
            if !parts.insert(p.id.as_str()) || p.damage_permille > 10000 || p.break_hp == Some(0) {
                return Err(format!("invalid or repeated part {}", p.id));
            }
        }
        let mut materials = BTreeSet::new();
        for m in &data.materials {
            name(&m.id)?;
            if !materials.insert(m.id.as_str())
                || m.friction_permille > 4000
                || m.restitution_permille > 1000
            {
                return Err(format!("invalid or repeated material {}", m.id));
            }
        }
        let mut bones = BTreeSet::new();
        let mut bodies = BTreeSet::new();
        let mut shapes = BTreeSet::new();
        let rest = Bone {
            id: String::new(),
            position: [0; 3],
            rotation: Rotation::default(),
        };
        for b in &mut data.bodies {
            name(&b.id)?;
            name(&b.bone)?;
            let mut inertia = b.mass.inertia_g_cm2;
            inertia.sort_unstable();
            if !bodies.insert(b.id.as_str())
                || !bones.insert(b.bone.clone())
                || b.shapes.is_empty()
                || b.mass.grams == 0
                || !bounded(b.mass.center, SIZE)
                || inertia[0] == 0
                || inertia[2] > 9_007_199_254_740_991
                || inertia[2] > inertia[0] + inertia[1]
            {
                return Err(format!("invalid body, bone binding or mass {}", b.id));
            }
            b.shapes.sort_by(|a, b| a.id.cmp(&b.id));
            for s in &b.shapes {
                name(&s.id)?;
                s.rotation.validate()?;
                if shapes.len() >= MAX_SHAPES
                    || !shapes.insert(s.id.clone())
                    || !parts.contains(s.part.as_str())
                    || !materials.contains(s.material.as_str())
                    || s.channels == Channels::default()
                    || !bounded(s.center, SIZE)
                {
                    return Err(format!("invalid shape or reference {}", s.id));
                }
                let (core, radius) = s.core(&rest).map_err(|e| format!("{}: {e}", s.id))?;
                core.bounds(radius).cells()?;
            }
        }
        let mut links = BTreeMap::new();
        for j in &data.joints {
            if !bodies.contains(j.parent.as_str())
                || !bodies.contains(j.child.as_str())
                || links.insert(j.child.as_str(), j.parent.as_str()).is_some()
                || !bounded(j.parent_anchor, SIZE)
                || !bounded(j.child_anchor, SIZE)
                || (0..3).any(|k| {
                    j.lower_deg[k] < -180 || j.upper_deg[k] > 180 || j.lower_deg[k] > j.upper_deg[k]
                })
            {
                return Err(format!("invalid joint {}", j.child));
            }
        }
        for mut node in links.keys().copied() {
            for i in 0..=links.len() {
                let Some(parent) = links.get(node) else {
                    break;
                };
                if i == links.len() {
                    return Err("joint cycle".into());
                }
                node = parent;
            }
        }
        Ok(Self {
            data,
            bones,
            shapes,
        })
    }
}
