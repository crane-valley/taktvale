use crate::rows;
use taktvale_gpu::*;

pub const GROUP_SIZE: [u32; 3] = [8, 8, 1];
pub const SOURCE: Slot = Slot::new(
    0,
    Stages::COMPUTE,
    Binding::Sampled {
        dimension: Dimension::D2Array,
        sample: Sample::Filtered,
    },
);
pub const TEXELS: Slot = Slot::new(0, Stages::COMPUTE, Binding::StorageWrite { stride: 4 });
pub const SMOOTH: Slot = Slot::new(0, Stages::COMPUTE, Binding::Sampler(SamplerDesc::LINEAR));
pub const DATA: DrawData = DrawData::Inline {
    bytes: Step::LAYOUT.bytes,
    stages: Stages::COMPUTE,
};

rows! {
    pub struct Step {
        size: [f32; 4],
        spacing: [f32; 4],
    }
}

/// Fills the mips of four channel textures with eight bits from their first
/// one. sRGB texels are averaged as light.
pub struct Mips {
    layout: GroupLayout,
    pipeline: ComputePipeline,
}

/// One texture whose first mip is written and in `SAMPLED_COMPUTE`, while the
/// others are undefined. All of them end in `after`.
#[derive(Clone, Copy)]
pub struct Item<'a> {
    pub texture: Texture,
    pub desc: TextureDesc<'a>,
    pub after: Access,
}

struct Level {
    buffer: Buffer,
    group: Group,
    data: Step,
    offset: u64,
    row_bytes: u32,
    layer_bytes: u64,
}

impl Mips {
    pub fn new<D: Device>(device: &mut D, code: &[u8]) -> Result<Self> {
        let layout = device.create_group_layout(&GroupLayoutDesc {
            name: "mips",
            slots: &[SOURCE, TEXELS, SMOOTH],
        })?;
        let signature = device.create_signature(&SignatureDesc {
            name: "mips",
            groups: [Some(layout), None, None],
            data: DATA,
        })?;
        let pipeline = device.create_compute_pipelines(&[ComputePipelineDesc {
            name: "mips",
            signature,
            shader: Shader {
                name: "mips",
                code,
                needs: ShaderFeatures::NONE,
            },
            group_size: GROUP_SIZE,
        }])?[0];
        Ok(Self { layout, pipeline })
    }

    pub fn fill<D: Device>(&self, device: &mut D, items: &[Item]) -> Result<Submission> {
        let mut made = vec![];
        for item in items {
            made.push(self.levels(device, item)?)
        }
        let recording = device.record()?;
        let mut c = recording.commands()?;
        for (item, levels) in items.iter().zip(&made) {
            c = self.record(c, item, levels)
        }
        let done = c.finish();
        let submission = recording.submit([done])?;
        for levels in made {
            if let Some(first) = levels.first() {
                device.destroy_buffer(first.buffer)?
            }
            for level in levels {
                device.destroy_group(level.group)?
            }
        }
        Ok(submission)
    }

    fn levels<D: Device>(&self, device: &mut D, item: &Item) -> Result<Vec<Level>> {
        let desc = &item.desc;
        let srgb = desc.format == Format::Rgba8Srgb;
        if !(srgb || desc.format == Format::Rgba8Unorm) || desc.shape != Shape::Flat {
            return Err(Error::unsupported(format!(
                "{}: mips of {:?} {:?}",
                desc.name, desc.shape, desc.format
            )));
        }
        if desc.mips == 1 {
            return Ok(vec![]);
        }
        let l = &device.support().limits;
        let (start, row_align) = (l.storage_align.max(l.copy_offset_align), l.copy_row_align);
        let (mut places, mut end) = (vec![], 0u64);
        for mip in 1..desc.mips {
            let [w, h] = desc.mip_size(mip);
            let row_bytes = desc.format.row_bytes(w).next_multiple_of(row_align);
            let layer_bytes = (row_bytes as u64 * h as u64).next_multiple_of(start as u64);
            places.push((end, row_bytes, layer_bytes));
            end += layer_bytes * desc.layers as u64
        }
        let buffer = device.create_buffer(&BufferDesc {
            name: "mips",
            size: end,
            uses: BufferUse::STORAGE_WRITE | BufferUse::COPY_SOURCE,
        })?;
        let mut levels = vec![];
        for (mip, (offset, row_bytes, layer_bytes)) in (1..).zip(places) {
            let source = TextureView {
                dimension: Dimension::D2Array,
                mips: (mip - 1, 1),
                ..TextureView::full(item.texture, desc)
            };
            let range = BufferRange {
                buffer,
                offset,
                size: layer_bytes * desc.layers as u64,
            };
            let group = device.create_group(&GroupDesc {
                name: "mips",
                layout: self.layout,
                bound: &[
                    Bound {
                        register: SOURCE.register,
                        resource: Resource::Texture(source),
                    },
                    Bound {
                        register: TEXELS.register,
                        resource: Resource::StorageWrite(range),
                    },
                ],
            })?;
            let [w, h] = desc.mip_size(mip).map(|s| s as f32);
            let data = Step {
                size: [w, h, f32::from(srgb), 0.],
                spacing: [row_bytes as f32 / 4., layer_bytes as f32 / 4., 0., 0.],
            };
            levels.push(Level {
                buffer,
                group,
                data,
                offset,
                row_bytes,
                layer_bytes,
            })
        }
        Ok(levels)
    }

    fn record<C: Commands>(&self, mut c: C, item: &Item, levels: &[Level]) -> C {
        let desc = &item.desc;
        let texture = |mips, before, after| Barrier::Texture {
            texture: item.texture,
            mips,
            layers: (0, desc.layers),
            before,
            after,
        };
        let mut before = Access::NONE;
        for (mip, level) in (1..).zip(levels) {
            let buffer = level.buffer;
            let mut barriers = vec![
                Barrier::Buffer {
                    buffer,
                    before,
                    after: Access::STORAGE_WRITE,
                },
                texture((mip, 1), Access::NONE, Access::COPY_TARGET),
            ];
            if mip > 1 {
                barriers.push(texture(
                    (mip - 1, 1),
                    Access::COPY_TARGET,
                    Access::SAMPLED_COMPUTE,
                ))
            }
            c.barriers(&barriers);
            let mut pass = c.compute("mips", None);
            pass.pipeline(self.pipeline);
            pass.group(0, level.group);
            pass.data(bytemuck::cast_slice(&level.data.rows()));
            let size = desc.mip_size(mip);
            let [x, y] = [0, 1].map(|i| size[i].div_ceil(GROUP_SIZE[i]));
            pass.dispatch([x, y, desc.layers]);
            c = pass.end();
            c.barriers(&[Barrier::Buffer {
                buffer,
                before: Access::STORAGE_WRITE,
                after: Access::COPY_SOURCE,
            }]);
            before = Access::COPY_SOURCE;
            let mut copies = c.copies("mips", None);
            for layer in 0..desc.layers {
                let from = BufferImage {
                    buffer,
                    offset: level.offset + level.layer_bytes * layer as u64,
                    row_bytes: level.row_bytes,
                };
                let to = TexturePart {
                    texture: item.texture,
                    mip,
                    layer,
                    origin: [0, 0],
                };
                copies.unpack_texture(from, to, size)
            }
            c = copies.end()
        }
        let last = desc.mips - 1;
        let mut barriers = vec![];
        if last > 0 {
            barriers.push(texture((last, 1), Access::COPY_TARGET, item.after))
        }
        if item.after != Access::SAMPLED_COMPUTE {
            barriers.push(texture(
                (0, last.max(1)),
                Access::SAMPLED_COMPUTE,
                item.after,
            ))
        }
        c.barriers(&barriers);
        c
    }
}
