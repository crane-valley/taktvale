use crate::{math::*, mesh::Mesh, parts};
use anyhow::{Context, Result, ensure};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{Arc, Weak},
};
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

pub const SOURCE: &str = include_str!("rig.wgsl");
const WARDEN: &[u8] = include_bytes!("../../art/warden.tvr");
const BELLBACK: &[u8] = include_bytes!("../../art/bellback.tvr");
const TILE: u32 = 128;
const RECORD: usize = 112;
const STRIDE: u64 = 40;

pub struct Draw {
    part: &'static str,
    at: V,
    basis: [V; 3],
    bend: V,
    colours: [u32; 4],
}

impl Draw {
    pub fn new(part: &'static str, at: V, basis: [V; 3], colours: [u32; 3]) -> Self {
        Self {
            part,
            at,
            basis,
            bend: V::default(),
            colours: [0xffffff, colours[0], colours[1], colours[2]],
        }
    }
    pub fn flex(mut self, v: V) -> Self {
        self.bend = v;
        self
    }

    pub(crate) fn translate(&mut self, delta: V) {
        self.at = self.at + delta;
    }
    pub fn resize_about(&mut self, origin: V, scale: f32) {
        self.at = origin + (self.at - origin) * scale;
        self.basis = self.basis.map(|axis| axis * scale);
        self.bend = self.bend * scale;
    }

    fn flow(&self, air: &crate::wind::Volume) -> V {
        let role = match self.part {
            "mantle" => 0.032,
            "mask" => 0.0058,
            "hat" => 0.019,
            _ => return self.bend,
        };
        let scale = self.basis[1].length();
        let side = self.basis[0].unit();
        let back = self.basis[2].unit();
        let v = air.velocity(self.at);
        let cross = v.dot(side);
        let along = v.dot(back);
        let lift = v.dot(Y);
        let movement = if self.part == "mantle" {
            side * cross
                + Y * (lift + 0.36 * cross.abs() + 0.26 * along.abs())
                + back * (along.max(-1.) + 0.29 * cross.abs())
        } else {
            side * cross + Y * lift + back * along
        };
        self.bend + movement * (role * scale / (1. + 0.003 * v.dot(v)).sqrt())
    }

    pub fn name(&self) -> &'static str {
        self.part
    }
    pub fn point(&self, local: V) -> V {
        self.at + self.basis[0] * local.0 + self.basis[1] * local.1 + self.basis[2] * local.2
    }
}

#[derive(Default)]
struct Book {
    bytes: Vec<u8>,
    ranges: BTreeMap<&'static str, (u32, u32)>,
}
impl Book {
    fn add(&mut self, data: &'static [u8]) -> Result<()> {
        for p in parts::unpack(data)? {
            let base = (self.bytes.len() / 4) as u32;
            self.bytes.extend_from_slice(p.points.as_flattened());
            let first = (self.bytes.len() / 4) as u32;
            for &pair in p.indices {
                let address = base + 4 * u32::from(u16::from_le_bytes(pair));
                self.bytes.extend(address.to_le_bytes());
            }
            ensure!(
                self.ranges
                    .insert(p.name, (first, p.indices.len() as u32))
                    .is_none(),
                "Duplicate part"
            );
        }
        Ok(())
    }
}

#[derive(Default)]
struct Batch {
    poses: Vec<u8>,
    tiles: Vec<u8>,
    vertices: u32,
}
impl Batch {
    fn build(
        ranges: &BTreeMap<&'static str, (u32, u32)>,
        m: &Mesh,
        air: &crate::wind::Volume,
    ) -> Result<Self> {
        let mut batch = Self {
            vertices: m.count(),
            ..Self::default()
        };
        for (i, p) in m.draws.iter().enumerate() {
            let &(first, count) = ranges
                .get(p.part)
                .with_context(|| format!("Missing character part {}", p.part))?;
            for n in [first, batch.vertices, count, (batch.tiles.len() / 4) as u32] {
                batch.poses.extend(n.to_le_bytes());
            }
            let mut vector = |v: V, w: f32| {
                for x in [v.0, v.1, v.2, w] {
                    batch.poses.extend(x.to_le_bytes());
                }
            };
            vector(p.at, 0.);
            for axis in p.basis {
                let length = axis.dot(axis);
                ensure!(
                    length > 1e-9 && length.is_finite(),
                    "Degenerate pose in {}",
                    p.part
                );
                vector(axis, 1. / length);
            }
            vector(p.flow(air), 0.);
            for v in p.colours {
                batch.poses.extend(v.to_le_bytes());
            }
            for _ in 0..count.div_ceil(TILE) {
                batch.tiles.extend((i as u32).to_le_bytes());
            }
            batch.vertices = batch
                .vertices
                .checked_add(count)
                .context("Too many character vertices")?;
        }
        debug_assert_eq!(batch.poses.len(), RECORD * m.draws.len());
        Ok(batch)
    }
}

#[derive(Default)]
struct Storage(RefCell<Option<Buffer>>);
impl Storage {
    fn reserve(&self, device: &Device, size: u64, vertex: bool) -> Result<Buffer> {
        let max = u64::from(device.limits().max_storage_buffer_binding_size)
            .min(device.limits().max_buffer_size);
        ensure!(size <= max, "Character buffer exceeds adapter limits");
        let mut cached = self.0.borrow_mut();
        if let Some(buffer) = cached.as_ref()
            && buffer.size() >= size
        {
            return Ok(buffer.clone());
        }
        let mut usage = BufferUsages::STORAGE | BufferUsages::COPY_DST;
        if vertex {
            usage |= BufferUsages::VERTEX;
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Character workspace"),
            size: (size.div_ceil(65536) * 65536).min(max),
            usage,
            mapped_at_creation: false,
        });
        *cached = Some(buffer.clone());
        Ok(buffer)
    }
    fn bytes(&self) -> u64 {
        self.0.borrow().as_ref().map_or(0, Buffer::size)
    }
}

pub struct Geometry {
    pub buffer: Buffer,
    pub count: u32,
}
impl Geometry {
    pub fn binding(&self) -> BindingResource<'_> {
        BindingResource::Buffer(BufferBinding {
            buffer: &self.buffer,
            offset: 0,
            size: BufferSize::new(u64::from(self.count) * STRIDE),
        })
    }
}

#[derive(Default)]
struct Prefix {
    owner: Weak<Vec<u8>>,
    writes: u64,
    bytes: u64,
}

impl Prefix {
    // A weak reference prevents address reuse without keeping old mesh data alive.
    fn update(&mut self, src: Option<&Arc<Vec<u8>>>, reallocated: bool) -> bool {
        let Some(data) = src else {
            self.owner = Weak::new();
            return false;
        };
        let next = Arc::downgrade(data);
        if !reallocated && self.owner.ptr_eq(&next) {
            return false;
        }
        self.owner = next;
        self.writes += 1;
        self.bytes += data.len() as u64;
        true
    }
}

pub struct Studio {
    pipeline: ComputePipeline,
    book: Buffer,
    ranges: BTreeMap<&'static str, (u32, u32)>,
    poses: Storage,
    tiles: Storage,
    vertices: Storage,
    prefix: RefCell<Prefix>,
}

impl Studio {
    pub fn new(device: &Device) -> Result<Self> {
        let mut source = Book::default();
        source.add(WARDEN)?;
        source.add(BELLBACK)?;
        let book = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("Character library"),
            contents: &source.bytes,
            usage: BufferUsages::STORAGE,
        });
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Character joints"),
            source: ShaderSource::Wgsl(SOURCE.into()),
        });
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("Pose characters"),
            layout: None,
            module: &module,
            entry_point: Some("articulate"),
            compilation_options: Default::default(),
            cache: None,
        });
        Ok(Self {
            pipeline,
            book,
            ranges: source.ranges,
            poses: Storage::default(),
            tiles: Storage::default(),
            vertices: Storage::default(),
            prefix: RefCell::default(),
        })
    }

    pub fn count(&self, m: &Mesh) -> u32 {
        m.count() + m.draws.iter().map(|d| self.ranges[d.part].1).sum::<u32>()
    }
    pub fn memory(&self) -> serde_json::Value {
        serde_json::json!({"source_bytes":self.book.size(),"pose_bytes":self.poses.bytes(),
            "tile_bytes":self.tiles.bytes(),"vertex_bytes":self.vertices.bytes(),
            "prefix_writes":self.prefix.borrow().writes,"prefix_bytes_uploaded":self.prefix.borrow().bytes})
    }

    pub fn apply(
        &self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        m: &Mesh,
        air: &crate::wind::Volume,
    ) -> Result<Geometry> {
        let batch = Batch::build(&self.ranges, m, air)?;
        let count = batch.vertices;
        let size = u64::from(count) * STRIDE;
        let need = size.max(120);
        let reallocated = need > self.vertices.bytes();
        let buffer = self.vertices.reserve(device, need, true)?;
        let upload = self
            .prefix
            .borrow_mut()
            .update(m.retained.as_ref(), reallocated);
        let mut offset = 0;
        if let Some(data) = &m.retained {
            offset = data.len() as u64;
            if upload && offset > 0 {
                queue.write_buffer(&buffer, 0, data);
            }
        }
        if !m.data.is_empty() {
            queue.write_buffer(&buffer, offset, &m.data);
        }
        if !batch.tiles.is_empty() {
            let blocks = (batch.tiles.len() / 4) as u32;
            ensure!(
                blocks <= device.limits().max_compute_workgroups_per_dimension,
                "Too many character tiles"
            );
            let poses = self
                .poses
                .reserve(device, batch.poses.len() as u64, false)?;
            let tiles = self
                .tiles
                .reserve(device, batch.tiles.len() as u64, false)?;
            queue.write_buffer(&poses, 0, &batch.poses);
            queue.write_buffer(&tiles, 0, &batch.tiles);
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("Pose characters"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: self.book.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: poses.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: tiles.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            });
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(blocks, 1, 1);
        }
        Ok(Geometry { buffer, count })
    }
}

pub fn identity() -> serde_json::Value {
    use sha2::{Digest, Sha256};
    serde_json::json!({"bellback":format!("{:x}",Sha256::digest(BELLBACK)),"warden":format!("{:x}",Sha256::digest(WARDEN)),"shader":format!("{:x}",Sha256::digest(SOURCE.as_bytes()))})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actors::{Walker, traveller};

    #[test]
    fn a_new_prefix_or_a_new_buffer_requires_an_upload() {
        let mut p = Prefix::default();
        let a = Arc::new(vec![1; 120]);
        let b = Arc::new(vec![2; 120]);
        assert!(p.update(Some(&a), true));
        assert!(!p.update(Some(&a.clone()), false));
        assert!(p.update(Some(&a), true));
        assert!(p.update(Some(&b), false));
        assert!(!p.update(None, false));
        assert!(p.update(Some(&b), false));
        assert_eq!((p.writes, p.bytes), (4, 480));
    }

    #[test]
    fn shared_parts_accept_all_guardian_studies() -> Result<()> {
        let mut source = Book::default();
        source.add(WARDEN)?;
        source.add(BELLBACK)?;
        for pose in 0..4 {
            let mut mesh = Mesh::default();
            crate::battle::beast::study(pose, &mut mesh);
            let batch = Batch::build(&source.ranges, &mesh, &Default::default())?;
            assert_eq!(batch.poses.len(), 29 * RECORD);
            assert!(batch.vertices > mesh.count());
        }
        Ok(())
    }

    #[test]
    fn joints_cover_pose_and_preserve_the_hit_tip() -> Result<()> {
        let mut book = Book::default();
        book.add(WARDEN)?;
        for (i, tip) in [
            V(0., 2.46, 0.43),
            V(1.36, 0.61, -0.83),
            V(-1.11, 1.59, -1.7),
        ]
        .into_iter()
        .enumerate()
        {
            let mut m = Mesh::default();
            m.sky();
            m.retained = Some(Arc::new(vec![0; 240]));
            let pose = Walker {
                feet: V::default(),
                time: i as f32,
                yaw: 0.26,
                stride: i as f32,
                lower: 0.,
                air: i == 1,
                cloak: 0x9183cf,
                swing: 1.,
                blade_tip: Some(tip),
            };
            traveller(&mut m, &pose);
            let blade = m.draws.iter().find(|d| d.part == "sabre").unwrap();
            assert!((blade.point(Y) - tip).length() < 0.00001);
            let mut wind = crate::wind::Volume::default();
            wind.refresh(crate::wind::Weather::read("gale")?, 0.5, V::default(), &[]);
            let mut affected = Vec::new();
            for draw in &m.draws {
                if draw.flow(&wind) != draw.bend {
                    affected.push(draw.name());
                }
            }
            affected.sort_unstable();
            assert_eq!(affected, ["hat", "mantle", "mask"]);
            let batch = Batch::build(&book.ranges, &m, &wind)?;
            assert_eq!(batch.poses.len(), 18 * RECORD);
            let mut expected = 9;
            let mut tile = 0;
            for (j, record) in batch.poses.as_chunks::<RECORD>().0.iter().enumerate() {
                let read = |at: usize| u32::from_le_bytes(record[at..at + 4].try_into().unwrap());
                assert_eq!(read(4), expected);
                assert_eq!(read(12), tile);
                let count = read(8);
                for _ in 0..count.div_ceil(TILE) {
                    let a = 4 * tile as usize;
                    assert_eq!(&batch.tiles[a..a + 4], &(j as u32).to_le_bytes());
                    tile += 1;
                }
                expected += count;
            }
            assert_eq!(batch.vertices, expected);
            assert_eq!(batch.tiles.len(), tile as usize * 4);
        }
        Ok(())
    }
}
