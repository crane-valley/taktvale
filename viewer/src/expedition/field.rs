use crate::math::V;
use anyhow::{Result, ensure};
use std::cell::Cell;
use wgpu::*;

const SIDE: u32 = 64;
const HEIGHT: u32 = 16;
const COUNT: u64 = SIDE as u64 * HEIGHT as u64 * SIDE as u64;
const GRID_BYTES: u64 = 4 * COUNT;
const RESIDENT: u64 = 3 * GRID_BYTES + 2 * 4 * 8 * COUNT;

// Every level moves by an integral number of cells, including across zero.
pub fn align(focus: V) -> V {
    let snap = |v: f32| (v / 1.25).round() * 1.25;
    V(snap(focus.0), snap(focus.1), snap(focus.2))
}

const LEVELS: [(u8, f64); 3] = [(3, 1.25), (1, 0.625), (2, 0.25)];
fn grids(count: u8) -> impl Iterator<Item = (u8, f64)> {
    LEVELS.into_iter().filter(move |&(level, _)| level <= count)
}

struct Scene<'a> {
    device: &'a Device,
    shader: &'a ShaderModule,
    uniform: &'a Buffer,
    shadow: &'a TextureView,
    world: &'a Buffer,
}

pub struct Field {
    pub views: [TextureView; 3],
    pub sampler: Sampler,
    work: Vec<Work>,
}
struct Work {
    level: u8,
    photons: Buffer,
    bake: ComputePipeline,
    shade: ComputePipeline,
    gather: ComputePipeline,
    filter: ComputePipeline,
    reemit: ComputePipeline,
    cache_surface: ComputePipeline,
    reflection: BindGroup,
    raw: TextureView,
    infill: BindGroup,
    smooth: BindGroup,
    static_cells: Buffer,
    active_cells: Buffer,
    cached: Cell<Option<V>>,
    scenery: Vec<(BindGroup, u32)>,
    radiance: BindGroup,
    probes: BindGroup,
}

fn group(
    device: &Device,
    stage: &ComputePipeline,
    bound: &[(u32, BindingResource<'_>)],
) -> BindGroup {
    let entries: Vec<_> = bound
        .iter()
        .map(|(binding, resource)| BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &stage.get_bind_group_layout(0),
        entries: &entries,
    })
}

impl Field {
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        uniform: &Buffer,
        shadow: &TextureView,
        world: &Buffer,
        levels: u8,
    ) -> Result<Self> {
        ensure!(levels <= 3, "Unsupported light grid count");
        let size = if levels > 0 {
            Extent3d {
                width: SIDE,
                height: 4 * HEIGHT,
                depth_or_array_layers: SIDE,
            }
        } else {
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            }
        };
        let volume = || {
            device
                .create_texture(&TextureDescriptor {
                    label: Some("Directional bounce"),
                    dimension: TextureDimension::D3,
                    size,
                    format: TextureFormat::Rgba16Float,
                    usage: TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING,
                    sample_count: 1,
                    mip_level_count: 1,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let sampler = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let base = volume();
        let views = std::array::from_fn(|i| {
            if i != 0 && i < levels as usize {
                volume()
            } else {
                base.clone()
            }
        });
        let scene = Scene {
            device,
            shader,
            uniform,
            shadow,
            world,
        };
        let mut work = Vec::with_capacity(levels.into());
        for (level, spacing) in grids(levels) {
            let w = Work::new(
                &scene,
                &views[usize::from(level - 1)],
                level,
                spacing,
                work.last(),
            )?;
            work.push(w);
        }
        Ok(Self {
            views,
            sampler,
            work,
        })
    }

    pub fn radiance(&self, level: u8) -> &TextureView {
        self.work
            .iter()
            .find(|w| w.level == level)
            .map_or(&self.views[0], |w| &w.raw)
    }
    pub fn bytes(&self) -> u64 {
        self.work.len() as u64 * RESIDENT
    }
    pub fn invalidate(&self) {
        for work in &self.work {
            work.cached.set(None);
        }
    }
    pub fn update(
        &self,
        device: &Device,
        encoder: &mut CommandEncoder,
        uniform: &Buffer,
        anchor: V,
        (actors, pages): (&crate::rig::Geometry, &crate::gpu::pages::Cache),
        [passes, levels, specular]: [u8; 3],
    ) {
        let active = || self.work.iter().filter(|w| w.level <= levels);
        let grid = [SIDE / 4, HEIGHT / 4, SIDE / 4];
        for work in active() {
            if work.cached.get() != Some(anchor) {
                encoder.clear_buffer(&work.static_cells, 0, None);
                for (scenery, count) in &work.scenery {
                    dispatch(encoder, &work.bake, scenery, [count.div_ceil(64), 1, 1]);
                }
                // The coarsest 80 m grid and its vertical offset fit inside 60 m.
                for (buffer, count) in pages.near(anchor, 60.) {
                    let tile = group(
                        device,
                        &work.bake,
                        &[
                            (0, uniform.as_entire_binding()),
                            (5, buffer.as_entire_binding()),
                            (6, work.static_cells.as_entire_binding()),
                        ],
                    );
                    dispatch(encoder, &work.bake, &tile, [(count / 3).div_ceil(64), 1, 1]);
                }
                work.cached.set(Some(anchor));
            }
            encoder.copy_buffer_to_buffer(&work.static_cells, 0, &work.active_cells, 0, GRID_BYTES);
            if actors.count >= 3 {
                let moving = group(
                    device,
                    &work.bake,
                    &[
                        (0, uniform.as_entire_binding()),
                        (5, actors.binding()),
                        (6, work.active_cells.as_entire_binding()),
                    ],
                );
                dispatch(
                    encoder,
                    &work.bake,
                    &moving,
                    [(actors.count / 3).div_ceil(64), 1, 1],
                );
            }
            dispatch(encoder, &work.shade, &work.radiance, grid);
        }
        // Fine rays can read the next grid. Finish each emission pass at
        // all scales before any probe consumes that pass.
        for pass in 0..passes {
            if pass > 0 {
                for work in active() {
                    dispatch(encoder, &work.reemit, &work.infill, grid);
                }
            }
            for work in active() {
                dispatch(encoder, &work.gather, &work.probes, grid);
                dispatch(encoder, &work.filter, &work.smooth, grid);
            }
        }
        // The filtered probes own all data needed by diffuse shading.
        // Reuse the raw gather texture after its last read for this frame.
        if specular != 0 {
            for w in active() {
                dispatch(encoder, &w.cache_surface, &w.reflection, grid);
            }
        }
    }
}

fn dispatch(
    encoder: &mut CommandEncoder,
    pipeline: &ComputePipeline,
    bind: &BindGroup,
    [x, y, z]: [u32; 3],
) {
    let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, &[]);
    pass.dispatch_workgroups(x, y, z);
}

const FACE_BYTES: u64 = 3 * 40;
fn scenery_ranges(size: u64, binding: u32, alignment: u32, groups: u32) -> Result<Vec<(u64, u32)>> {
    ensure!(
        size.is_multiple_of(FACE_BYTES) && alignment > 0,
        "Incomplete scenery triangle"
    );
    // A binding begins on both a triangle boundary and a storage offset boundary.
    // The voxel shader combines batches with the same atomic maximum as one pass.
    let step = u64::from(alignment) * FACE_BYTES;
    let limit = u64::from(binding).min(u64::from(groups) * 64 * FACE_BYTES);
    let span = limit / step * step;
    ensure!(span > 0, "Adapter cannot bind an aligned scenery batch");
    let mut offset = 0;
    let mut result = Vec::new();
    while offset < size {
        let bytes = span.min(size - offset);
        result.push((offset, (bytes / FACE_BYTES) as u32));
        offset += bytes;
    }
    Ok(result)
}

impl Work {
    fn new(
        scene: &Scene<'_>,
        texture: &TextureView,
        level: u8,
        spacing: f64,
        outer: Option<&Self>,
    ) -> Result<Self> {
        let Scene {
            device,
            shader,
            uniform,
            shadow,
            world,
        } = *scene;
        let limits = device.limits();
        let ranges = scenery_ranges(
            world.size(),
            limits.max_storage_buffer_binding_size,
            limits.min_storage_buffer_offset_alignment,
            limits.max_compute_workgroups_per_dimension,
        )?;
        let pipeline = |name: &str| {
            device.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(name),
                layout: None,
                module: shader,
                entry_point: Some(name),
                compilation_options: PipelineCompilationOptions {
                    constants: &[("CELL", spacing)],
                    ..Default::default()
                },
                cache: None,
            })
        };
        let grid = |name: &str| {
            device.create_buffer(&BufferDescriptor {
                label: Some(name),
                size: GRID_BYTES,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let bake = pipeline("voxelize");
        let shade = pipeline("illuminate");
        let gather = pipeline("gather_light");
        let filter = pipeline("smooth_probes");
        let reemit = pipeline("second_bounce");
        let cache_surface = pipeline("cache_surface");
        let raw = device
            .create_texture(&TextureDescriptor {
                label: Some("Raw probe samples"),
                dimension: TextureDimension::D3,
                size: Extent3d {
                    width: SIDE,
                    height: HEIGHT * 4,
                    depth_or_array_layers: SIDE,
                },
                format: TextureFormat::Rgba16Float,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING,
                sample_count: 1,
                mip_level_count: 1,
                view_formats: &[],
            })
            .create_view(&Default::default());

        let static_cells = grid("Terrain cells");
        let active_cells = grid("Terrain and actor cells");
        let photons = grid("Outgoing diffuse light");
        let scenery = ranges
            .into_iter()
            .map(|(offset, count)| {
                let faces = BindingResource::Buffer(BufferBinding {
                    buffer: world,
                    offset,
                    size: BufferSize::new(u64::from(count) * FACE_BYTES),
                });
                let bind = group(
                    device,
                    &bake,
                    &[
                        (0, uniform.as_entire_binding()),
                        (5, faces),
                        (6, static_cells.as_entire_binding()),
                    ],
                );
                (bind, count)
            })
            .collect();
        let radiance = group(
            device,
            &shade,
            &[
                (0, uniform.as_entire_binding()),
                (1, BindingResource::TextureView(shadow)),
                (7, active_cells.as_entire_binding()),
                (8, photons.as_entire_binding()),
            ],
        );
        let infill = group(
            device,
            &reemit,
            &[
                (3, BindingResource::TextureView(texture)),
                (7, active_cells.as_entire_binding()),
                (8, photons.as_entire_binding()),
            ],
        );
        let probes = group(
            device,
            &gather,
            &[
                (0, uniform.as_entire_binding()),
                (7, active_cells.as_entire_binding()),
                (9, photons.as_entire_binding()),
                (
                    20,
                    outer
                        .map_or(&active_cells, |w| &w.active_cells)
                        .as_entire_binding(),
                ),
                (
                    21,
                    outer.map_or(&photons, |w| &w.photons).as_entire_binding(),
                ),
                (10, BindingResource::TextureView(&raw)),
            ],
        );
        let smooth = group(
            device,
            &filter,
            &[
                (7, active_cells.as_entire_binding()),
                (10, BindingResource::TextureView(texture)),
                (11, BindingResource::TextureView(&raw)),
            ],
        );
        let reflection = group(
            device,
            &cache_surface,
            &[
                (0, uniform.as_entire_binding()),
                (7, active_cells.as_entire_binding()),
                (9, photons.as_entire_binding()),
                (10, BindingResource::TextureView(&raw)),
            ],
        );
        Ok(Self {
            level,
            raw,
            reflection,
            cache_surface,
            photons,
            bake,
            shade,
            gather,
            filter,
            reemit,
            infill,
            smooth,
            static_cells,
            active_cells,
            scenery,
            radiance,
            probes,
            cached: Cell::new(None),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aligned_cells_and_parent_order() {
        assert_eq!(grids(0).count(), 0);
        assert_eq!(grids(1).collect::<Vec<_>>(), [(1, 0.625)]);
        assert_eq!(grids(2).collect::<Vec<_>>(), [(1, 0.625), (2, 0.25)]);
        assert_eq!(grids(3).collect::<Vec<_>>(), LEVELS);
        for k in -72..72 {
            let x = k as f32 * 1.25;
            let z = align(V(x - 0.621, x + 0.622, x));
            assert_eq!(z, V(x, x, x));
            assert_eq!(align(V(x - 0.626, x + 0.626, x)), V(x - 1.25, x + 1.25, x));
            for (_, s) in LEVELS {
                assert_eq!((f64::from(z.0) / s).fract(), 0.);
            }
        }
        assert_eq!(RESIDENT * 3, 14_942_208);
    }
    #[test]
    fn split_large_scenery_without_losing_a_triangle() -> Result<()> {
        for (binding, groups) in [(128 << 20, 65535), (512 << 20, 512), (30720, 4)] {
            let size = FACE_BYTES * 1_532_027;
            let mut end = 0;
            let ranges = scenery_ranges(size, binding, 256, groups)?;
            assert!(ranges.len() > 1);
            for (offset, count) in ranges {
                assert_eq!(offset, end);
                assert!(offset.is_multiple_of(256) && count > 0);
                assert!(count.div_ceil(64) <= groups);
                let bytes = u64::from(count) * FACE_BYTES;
                assert!(bytes <= u64::from(binding));
                end += bytes;
            }
            assert_eq!(end, size);
        }
        assert!(scenery_ranges(119, 32768, 256, 8).is_err());
        assert!(scenery_ranges(120, 119, 256, 8).is_err());
        Ok(())
    }
}
