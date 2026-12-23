//! TVCP v1. Explicit little-endian fields keep file bytes independent of Rust layout.
use crate::asset::MAX_NAME;
use crate::geometry::{MAX_HULL, SIZE};
use crate::{
    Asset, Body, Channels, Geometry, Joint, MAX_BODIES, MAX_BYTES, MAX_PARTS, MAX_SHAPES, Mass,
    Material, Part, Point, Response, Result, Rig, Rotation, Shape,
};

pub(crate) const MAGIC: &[u8; 4] = b"TVCP";
const VERSION: u16 = 1;
const _: () = assert!(MAX_NAME <= 255 && MAX_HULL <= 255 && SIZE <= i32::MAX as i64);
const _: () = assert!(
    11 + (1 + MAX_NAME)
        + MAX_PARTS * (2 * (1 + MAX_NAME) + 10)
        + MAX_BODIES * (2 * (1 + MAX_NAME) + 41 + 39)
        + MAX_SHAPES * (1 + MAX_NAME + 26 + MAX_HULL * 12)
        <= MAX_BYTES
);

/// Keep one validated copy of a small, statically linked rig for the process lifetime.
/// Streamed assets use `Rig::from_cooked` directly so their owner can unload them.
pub struct EmbeddedRig {
    bytes: &'static [u8],
    decoded: std::sync::OnceLock<Result<Rig>>,
}

impl EmbeddedRig {
    pub const fn new(bytes: &'static [u8]) -> Self {
        Self {
            bytes,
            decoded: std::sync::OnceLock::new(),
        }
    }

    pub fn get(&self) -> Result<&Rig> {
        self.decoded
            .get_or_init(|| Rig::from_cooked(self.bytes))
            .as_ref()
            .map_err(Clone::clone)
    }
}

impl Rig {
    /// Encode a validated rig. Table order and JSON spelling do not affect the payload.
    pub fn cook(&self) -> Vec<u8> {
        let a = self.indexed();
        let mut w = Writer(Vec::new());
        w.0.extend(MAGIC);
        w.0.extend(VERSION.to_le_bytes());
        w.0.extend([
            a.version,
            a.materials.len() as u8,
            a.parts.len() as u8,
            a.bodies.len() as u8,
            a.joints.len() as u8,
        ]);
        w.name(&a.model);
        for m in &a.materials {
            w.name(&m.id);
            w.0.extend(m.friction_permille.to_le_bytes());
            w.0.extend(m.restitution_permille.to_le_bytes());
        }
        for p in &a.parts {
            w.name(&p.id);
            w.0.extend(p.damage_permille.to_le_bytes());
            w.0.extend(p.break_hp.unwrap_or(0).to_le_bytes());
        }
        for b in &a.bodies {
            w.name(&b.id);
            w.name(&b.bone);
            w.0.extend(b.mass.grams.to_le_bytes());
            w.point(b.mass.center);
            for v in b.mass.inertia_g_cm2 {
                w.0.extend(v.to_le_bytes());
            }
            w.0.push(b.shapes.len() as u8);
            for s in &b.shapes {
                w.name(&s.id);
                w.0.extend([s.part, s.material]);
                w.0.extend(encode_channels(s.channels).to_le_bytes());
                w.point(s.center);
                for v in s.rotation.0 {
                    w.0.extend((v as i16).to_le_bytes());
                }
                match &s.geometry {
                    Geometry::Sphere { radius } => {
                        w.0.push(0);
                        w.scalar(*radius);
                    }
                    Geometry::Capsule {
                        radius,
                        half_length,
                    } => {
                        w.0.push(1);
                        w.scalar(*radius);
                        w.scalar(*half_length);
                    }
                    Geometry::Box { half_extents } => {
                        w.0.push(2);
                        w.point(*half_extents);
                    }
                    Geometry::Convex { points } => {
                        w.0.extend([3, points.len() as u8]);
                        for &p in points {
                            w.point(p);
                        }
                    }
                }
            }
        }
        for j in &a.joints {
            w.0.extend([j.parent, j.child, u8::from(j.collide)]);
            w.point(j.parent_anchor);
            w.point(j.child_anchor);
            for angle in j.lower_deg.into_iter().chain(j.upper_deg) {
                w.0.extend(angle.to_le_bytes());
            }
        }
        w.0
    }

    /// Load just the binary format. Both decoders use the same semantic checks.
    pub fn from_cooked(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        if bytes.len() > MAX_BYTES || &r.take()? != MAGIC || r.u16()? != VERSION {
            return Err("unexpected compound format, version or length".into());
        }
        let version = r.byte()?;
        let nm = r.count(1, MAX_PARTS)?;
        let np = r.count(1, MAX_PARTS)?;
        let nb = r.count(1, MAX_BODIES)?;
        let nj = r.count(0, nb - 1)?;
        let model = r.name()?;
        let mut materials = Vec::with_capacity(nm);
        for _ in 0..nm {
            materials.push(Material {
                id: r.name()?,
                friction_permille: r.u16()?,
                restitution_permille: r.u16()?,
            });
        }
        let mut parts = Vec::with_capacity(np);
        for _ in 0..np {
            parts.push(Part {
                id: r.name()?,
                damage_permille: r.u16()?,
                break_hp: match r.u32()? {
                    0 => None,
                    hp => Some(hp),
                },
            });
        }
        let mut bodies = Vec::with_capacity(nb);
        let mut remaining = MAX_SHAPES;
        for _ in 0..nb {
            let id = r.name()?;
            let bone = r.name()?;
            let mass = Mass {
                grams: r.u32()?,
                center: r.point()?,
                inertia_g_cm2: [r.u64()?, r.u64()?, r.u64()?],
            };
            let ns = r.count(1, remaining)?;
            remaining -= ns;
            let mut shapes = Vec::with_capacity(ns);
            for _ in 0..ns {
                shapes.push(r.shape()?);
            }
            bodies.push(Body {
                id,
                bone,
                mass,
                shapes,
            });
        }
        let mut joints = Vec::with_capacity(nj);
        for _ in 0..nj {
            joints.push(Joint {
                parent: r.byte()?,
                child: r.byte()?,
                collide: r.count(0, 1)? != 0,
                parent_anchor: r.point()?,
                child_anchor: r.point()?,
                lower_deg: [r.i16()?, r.i16()?, r.i16()?],
                upper_deg: [r.i16()?, r.i16()?, r.i16()?],
            });
        }
        if !r.0.is_empty() {
            return Err("trailing compound data".into());
        }
        Self::bind(Asset {
            version,
            model,
            materials,
            parts,
            bodies,
            joints,
        })
    }
}

fn encode_channels(c: Channels) -> u16 {
    let mut bits = 0;
    for v in [c.ragdoll, c.cloth, c.attack, c.damage, c.movement] {
        bits = (bits << 2)
            | match v {
                Response::Ignore => 0,
                Response::Overlap => 1,
                Response::Block => 2,
            };
    }
    bits
}

fn decode_channels(mut bits: u16) -> Result<Channels> {
    if bits >> 10 != 0 {
        return Err("invalid reserved channel bits".into());
    }
    let mut next = || -> Result<Response> {
        let tag = bits & 3;
        bits >>= 2;
        match tag {
            0 => Ok(Response::Ignore),
            1 => Ok(Response::Overlap),
            2 => Ok(Response::Block),
            _ => Err("invalid response".into()),
        }
    };
    Ok(Channels {
        movement: next()?,
        damage: next()?,
        attack: next()?,
        cloth: next()?,
        ragdoll: next()?,
    })
}

struct Writer(Vec<u8>);
impl Writer {
    fn name(&mut self, id: &str) {
        self.0.push(id.len() as u8);
        self.0.extend(id.as_bytes());
    }
    fn scalar(&mut self, v: i64) {
        // Rig validation bounds all authored local coordinates by 2^16.
        self.0.extend((v as i32).to_le_bytes());
    }
    fn point(&mut self, p: Point) {
        for v in p {
            self.scalar(v);
        }
    }
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (bytes, rest) = self
            .0
            .split_first_chunk()
            .ok_or("truncated compound data")?;
        self.0 = rest;
        Ok(*bytes)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn i16(&mut self) -> Result<i16> {
        Ok(i16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn scalar(&mut self) -> Result<i64> {
        Ok(i64::from(i32::from_le_bytes(self.take()?)))
    }
    fn point(&mut self) -> Result<Point> {
        Ok([self.scalar()?, self.scalar()?, self.scalar()?])
    }
    fn count(&mut self, min: usize, max: usize) -> Result<usize> {
        let n = usize::from(self.byte()?);
        if !(min..=max).contains(&n) {
            return Err("invalid compound count or flag".into());
        }
        Ok(n)
    }
    fn name(&mut self) -> Result<String> {
        let n = self.count(1, MAX_NAME)?;
        let (data, rest) = self
            .0
            .split_at_checked(n)
            .ok_or("truncated compound name")?;
        self.0 = rest;
        Ok(std::str::from_utf8(data)
            .map_err(|_| "invalid compound name")?
            .to_owned())
    }
    fn shape(&mut self) -> Result<Shape<u8>> {
        let id = self.name()?;
        let part = self.byte()?;
        let material = self.byte()?;
        let channels = decode_channels(self.u16()?)?;
        let center = self.point()?;
        let rotation =
            Rotation([self.i16()?, self.i16()?, self.i16()?, self.i16()?].map(i32::from));
        let geometry = match self.byte()? {
            0 => Geometry::Sphere {
                radius: self.scalar()?,
            },
            1 => Geometry::Capsule {
                radius: self.scalar()?,
                half_length: self.scalar()?,
            },
            2 => Geometry::Box {
                half_extents: self.point()?,
            },
            3 => {
                let count = self.count(4, MAX_HULL)?;
                let mut points = Vec::with_capacity(count);
                for _ in 0..count {
                    points.push(self.point()?);
                }
                Geometry::Convex { points }
            }
            _ => return Err("unknown shape geometry".into()),
        };
        Ok(Shape {
            id,
            part,
            material,
            channels,
            center,
            rotation,
            geometry,
        })
    }
}
