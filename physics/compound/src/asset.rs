//! Authored data is independent of the mesh topology, the pose and the instance.
use crate::geometry::{Core, SIZE, add, bounded};
use crate::{Point, Result, coords};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};

const _: () = assert!(MAX_BODIES <= 64 && MAX_PARTS <= 64 && MAX_SHAPES <= 128);

pub(crate) const MAX_NAME: usize = 48;
pub const MAX_BODIES: usize = 64;
pub const MAX_SHAPES: usize = 128;
pub const MAX_PARTS: usize = 64;

pub(crate) fn name(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > MAX_NAME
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
        if point == [0; 3] || self.0[..3] == [0; 3] {
            return point;
        }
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
pub struct Shape<I = String> {
    pub id: String,
    pub part: I,
    pub material: I,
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
pub struct Body<I = String> {
    pub id: String,
    pub bone: String,
    pub mass: Mass,
    pub shapes: Vec<Shape<I>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Joint<I = String> {
    pub parent: I,
    pub child: I,
    pub parent_anchor: Point,
    pub child_anchor: Point,
    pub lower_deg: [i16; 3],
    pub upper_deg: [i16; 3],
    #[serde(default)]
    pub collide: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Asset<I = String> {
    pub version: u8,
    pub model: String,
    pub materials: Vec<Material>,
    pub parts: Vec<Part>,
    pub bodies: Vec<Body<I>>,
    #[serde(default)]
    pub joints: Vec<Joint<I>>,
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

impl<I> Shape<I> {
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

impl<I> Asset<I> {
    // The editor and the runtime share all fields except the cross-table references.
    fn map_links<O>(
        self,
        part: impl Fn(&[Part], I) -> Result<O>,
        material: impl Fn(&[Material], I) -> Result<O>,
        body: impl Fn(&[Body<I>], I) -> Result<O>,
    ) -> Result<Asset<O>> {
        let mut joints = Vec::with_capacity(self.joints.len());
        for j in self.joints {
            joints.push(Joint {
                parent: body(&self.bodies, j.parent)?,
                child: body(&self.bodies, j.child)?,
                parent_anchor: j.parent_anchor,
                child_anchor: j.child_anchor,
                lower_deg: j.lower_deg,
                upper_deg: j.upper_deg,
                collide: j.collide,
            });
        }
        let mut bodies = Vec::with_capacity(self.bodies.len());
        for b in self.bodies {
            let mut shapes = Vec::with_capacity(b.shapes.len());
            for s in b.shapes {
                shapes.push(Shape {
                    id: s.id,
                    part: part(&self.parts, s.part)?,
                    material: material(&self.materials, s.material)?,
                    channels: s.channels,
                    center: s.center,
                    rotation: s.rotation,
                    geometry: s.geometry,
                });
            }
            bodies.push(Body {
                id: b.id,
                bone: b.bone,
                mass: b.mass,
                shapes,
            });
        }
        Ok(Asset {
            version: self.version,
            model: self.model,
            materials: self.materials,
            parts: self.parts,
            bodies,
            joints,
        })
    }

    fn check_counts(&self) -> Result<()> {
        if self.version != 1
            || !(1..=MAX_BODIES).contains(&self.bodies.len())
            || !(1..=MAX_PARTS).contains(&self.parts.len())
            || !(1..=MAX_PARTS).contains(&self.materials.len())
            || self.joints.len() >= self.bodies.len()
            || self.bodies.iter().map(|b| b.shapes.len()).sum::<usize>() > MAX_SHAPES
        {
            return Err("invalid asset version or table size".into());
        }
        Ok(())
    }
}

fn slot<T>(table: &[T], name: impl Fn(&T) -> &str, key: String) -> Result<u8> {
    table
        .binary_search_by(|row| name(row).cmp(&key))
        .map(|i| i as u8)
        .map_err(|_| format!("unknown reference {key}"))
}

/// Only validated, canonical assets can be posed. Slots are local to one rig.
#[derive(Debug)]
pub struct Rig {
    pub(crate) data: Arc<Asset<u8>>,
    pub(crate) bones: Vec<u8>,
    pub(crate) shapes: Vec<(u8, u8)>,
    named: OnceLock<Asset>,
}

impl Rig {
    /// Accept both editable JSON and a cooked rig in authoring tools.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.starts_with(crate::cook::MAGIC) {
            Self::from_cooked(bytes)
        } else {
            Self::read_json(bytes)
        }
    }

    pub fn read_json(bytes: &[u8]) -> Result<Self> {
        Self::compile(crate::decode(bytes)?)
    }

    /// Reconstruct string links on demand for callers editing the authored representation.
    pub fn asset(&self) -> &Asset {
        self.named.get_or_init(|| {
            self.indexed()
                .clone()
                .map_links(
                    |parts, i| Ok(parts[usize::from(i)].id.clone()),
                    |materials, i| Ok(materials[usize::from(i)].id.clone()),
                    |bodies, i| Ok(bodies[usize::from(i)].id.clone()),
                )
                .expect("validated slots")
        })
    }

    /// Canonical tables. Shape part/material and joint parent/child are zero-based indices.
    pub fn indexed(&self) -> &Asset<u8> {
        &self.data
    }

    pub fn part(&self, id: &str) -> Option<&Part> {
        self.part_slot(id).map(|i| &self.data.parts[i])
    }

    pub(crate) fn part_slot(&self, id: &str) -> Option<usize> {
        self.data
            .parts
            .binary_search_by(|p| p.id.as_str().cmp(id))
            .ok()
    }

    pub fn compile(mut data: Asset) -> Result<Self> {
        data.check_counts()?;
        data.bodies.sort_by(|a, b| a.id.cmp(&b.id));
        data.parts.sort_by(|a, b| a.id.cmp(&b.id));
        data.materials.sort_by(|a, b| a.id.cmp(&b.id));
        data.joints.sort_by(|a, b| a.child.cmp(&b.child));
        for b in &mut data.bodies {
            b.shapes.sort_by(|a, b| a.id.cmp(&b.id));
        }
        Self::bind(data.map_links(
            |parts, key| slot(parts, |p| &p.id, key),
            |materials, key| slot(materials, |m| &m.id, key),
            |bodies, key| slot(bodies, |b| &b.id, key),
        )?)
    }

    pub(crate) fn bind(data: Asset<u8>) -> Result<Self> {
        name(&data.model)?;
        data.check_counts()?;
        if !data.bodies.is_sorted_by(|a, b| a.id < b.id)
            || !data.parts.is_sorted_by(|a, b| a.id < b.id)
            || !data.materials.is_sorted_by(|a, b| a.id < b.id)
            || !data.joints.is_sorted_by(|a, b| a.child < b.child)
        {
            return Err("repeated or unordered table entry".into());
        }
        for p in &data.parts {
            name(&p.id)?;
            if p.damage_permille > 10000 || p.break_hp == Some(0) {
                return Err(format!("invalid part {}", p.id));
            }
        }
        for m in &data.materials {
            name(&m.id)?;
            if m.friction_permille > 4000 || m.restitution_permille > 1000 {
                return Err(format!("invalid material {}", m.id));
            }
        }
        let mut bones = Vec::with_capacity(data.bodies.len());
        let mut shapes = Vec::with_capacity(data.bodies.iter().map(|b| b.shapes.len()).sum());
        let rest = Bone {
            id: String::new(),
            position: [0; 3],
            rotation: Rotation::default(),
        };
        for (i, b) in data.bodies.iter().enumerate() {
            name(&b.id)?;
            name(&b.bone)?;
            let mut inertia = b.mass.inertia_g_cm2;
            inertia.sort_unstable();
            if b.shapes.is_empty()
                || !b.shapes.is_sorted_by(|a, b| a.id < b.id)
                || b.mass.grams == 0
                || !bounded(b.mass.center, SIZE)
                || inertia[0] == 0
                || inertia[2] > 9_007_199_254_740_991
                || inertia[2] > inertia[0] + inertia[1]
            {
                return Err(format!("invalid body, shapes or mass {}", b.id));
            }
            bones.push(i as u8);
            for (k, s) in b.shapes.iter().enumerate() {
                name(&s.id)?;
                s.rotation.validate()?;
                if usize::from(s.part) >= data.parts.len()
                    || usize::from(s.material) >= data.materials.len()
                    || s.channels == Channels::default()
                    || !bounded(s.center, SIZE)
                {
                    return Err(format!("invalid shape or reference {}", s.id));
                }
                let (core, radius) = s.core(&rest).map_err(|e| format!("{}: {e}", s.id))?;
                core.bounds(radius).cells()?;
                shapes.push((i as u8, k as u8));
            }
        }
        let bone_name = |i: &u8| &data.bodies[usize::from(*i)].bone;
        bones.sort_unstable_by_key(bone_name);
        let shape_name =
            |&(i, k): &(u8, u8)| &data.bodies[usize::from(i)].shapes[usize::from(k)].id;
        shapes.sort_unstable_by_key(shape_name);
        if bones
            .windows(2)
            .any(|w| bone_name(&w[0]) == bone_name(&w[1]))
            || shapes
                .windows(2)
                .any(|w| shape_name(&w[0]) == shape_name(&w[1]))
        {
            return Err("duplicate bone or shape".into());
        }
        let mut links = [None; MAX_BODIES];
        for j in &data.joints {
            if usize::from(j.parent) >= data.bodies.len()
                || usize::from(j.child) >= data.bodies.len()
                || !bounded(j.parent_anchor, SIZE)
                || !bounded(j.child_anchor, SIZE)
                || (0..3).any(|k| {
                    j.lower_deg[k] < -180 || j.upper_deg[k] > 180 || j.lower_deg[k] > j.upper_deg[k]
                })
            {
                return Err(format!("invalid joint {}", j.child));
            }
            links[usize::from(j.child)] = Some(j.parent);
        }
        for j in &data.joints {
            let mut node = j.child;
            let mut seen = 0u64;
            while let Some(parent) = links[usize::from(node)] {
                if seen & (1 << node) != 0 {
                    return Err("joint cycle".into());
                }
                seen |= 1 << node;
                node = parent;
            }
        }
        Ok(Self {
            data: Arc::new(data),
            bones,
            shapes,
            named: OnceLock::new(),
        })
    }
}
