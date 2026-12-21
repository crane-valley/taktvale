use super::pages::Bounds;
use super::*;
use crate::{
    forest::{self, COUNT, LEVELS, LIMIT, STRIDE},
    math::Y,
};
use std::ops::Range;

type Pass = (RenderPipeline, BindGroup);
struct Bound {
    pass: Pass,
    roots: BindGroup,
}
impl Bound {
    fn new(
        device: &Device,
        pass: Pass,
        buffer: &Buffer,
        binding: u32,
        joints: Option<(&Buffer, &TextureView, &Sampler)>,
    ) -> Self {
        let mut entries = vec![BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        }];
        if let Some((j, atlas, filter)) = joints {
            entries.push(BindGroupEntry {
                binding: 3,
                resource: j.as_entire_binding(),
            });
            entries.push(BindGroupEntry {
                binding: 4,
                resource: BindingResource::TextureView(atlas),
            });
            entries.push(BindGroupEntry {
                binding: 5,
                resource: BindingResource::Sampler(filter),
            });
        }
        let roots = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Plant table"),
            layout: &pass.0.get_bind_group_layout(1),
            entries: &entries,
        });
        Self { pass, roots }
    }
}
pub(super) struct Pipelines {
    pub sun: Pass,
    pub view: Pass,
    pub reflection: Option<Pass>,
}
#[derive(Default)]
struct Batch {
    light: Vec<[u8; 4]>,
    both: Vec<[u8; 4]>,
    scene: Vec<[u8; 4]>,
    shadow: Range<u32>,
    colour: Range<u32>,
}

impl Batch {
    fn append(&mut self, dst: &mut Vec<[u8; 4]>) {
        let start = dst.len() as u32;
        dst.append(&mut self.light);
        let visible = dst.len() as u32;
        dst.append(&mut self.both);
        self.shadow = start..dst.len() as u32;
        dst.append(&mut self.scene);
        self.colour = visible..dst.len() as u32;
    }
}

struct Sun {
    right: V,
    up: V,
    toward: V,
    focus: V,
}
impl Sun {
    fn new(toward: V, focus: V) -> Self {
        let right = toward.cross(Y).unit();
        let up = right.cross(toward);
        Self {
            right,
            up,
            toward,
            focus,
        }
    }
    fn covers(&self, b: Bounds) -> bool {
        // Match light_space so trees behind the camera can still cast into the view.
        let d = b.centre - self.focus;
        d.dot(self.right).abs() <= 26. + b.radius
            && d.dot(self.up).abs() <= 26. + b.radius
            && d.dot(self.toward).abs() <= 55. + b.radius
    }
}

struct Cover {
    patch: crate::cover::gpu::Patch,
    view: Bound,
    sun: Bound,
    mirror: Option<Bound>,
}
impl Cover {
    fn new(device: &Device, p: Pipelines) -> Result<Self> {
        let patch = crate::cover::gpu::Patch::new(device, lighting::get().lean)?;
        let bind = |pass| Bound::new(device, pass, patch.roots(), 2, None);
        let view = bind(p.view);
        let sun = bind(p.sun);
        let mirror = p.reflection.map(bind);
        Ok(Self {
            patch,
            view,
            sun,
            mirror,
        })
    }
    fn draw(&self, pass: &mut RenderPass<'_>, bound: &Bound) {
        pass.set_pipeline(&bound.pass.0);
        pass.set_bind_group(0, &bound.pass.1, &[]);
        pass.set_bind_group(1, &bound.roots, &[]);
        self.patch.draw(pass);
    }
}

pub(super) struct Grove {
    cover: Option<Cover>,
    models: Buffer,
    joints: Buffer,
    roots: Buffer,
    order: Buffer,
    previous: Vec<[u8; 4]>,
    radii: [f32; 2],
    shapes: [Range<u32>; COUNT],
    groups: [Batch; COUNT],
    staging: Vec<[u8; 4]>,
    view: Bound,
    sun: Bound,
    mirror: Option<Bound>,
    root_updates: u64,
    root_bytes: u64,
    changes: u64,
    sent: u64,
    plants: usize,
}
impl Grove {
    pub fn new(
        device: &Device,
        queue: &Queue,
        pipelines: Pipelines,
        cover: Option<Pipelines>,
    ) -> Result<Self> {
        let forest::Library {
            data,
            spans: shapes,
            joints,
            radii,
        } = forest::Library::bake(forest::trees::get())?;
        let joints = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("Shared branch pivots"),
            contents: joints.as_flattened(),
            usage: BufferUsages::STORAGE,
        });
        use forest::leaves;
        let atlas = device.create_texture_with_data(
            queue,
            &TextureDescriptor {
                label: Some("Fir and maple sprays"),
                size: Extent3d {
                    width: leaves::SIDE as u32,
                    height: leaves::SIDE as u32,
                    depth_or_array_layers: leaves::LAYERS as u32,
                },
                mip_level_count: leaves::LEVELS,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rg8Unorm,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            util::TextureDataOrder::LayerMajor,
            &leaves::atlas(),
        );
        let view = atlas.create_view(&TextureViewDescriptor::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            ..Default::default()
        });
        let models = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("Plant models"),
            contents: &data,
            usage: BufferUsages::VERTEX,
        });
        let roots = device.create_buffer(&BufferDescriptor {
            label: Some("Forest and meadow placements"),
            size: (LIMIT * STRIDE) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let order = device.create_buffer(&BufferDescriptor {
            label: Some("Visible vegetation"),
            size: (LIMIT * 4) as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = |pass| Bound::new(device, pass, &roots, 1, Some((&joints, &view, &sampler)));
        let sun = bind(pipelines.sun);
        let view = bind(pipelines.view);
        let mirror = pipelines.reflection.map(bind);
        Ok(Self {
            cover: cover.map(|p| Cover::new(device, p)).transpose()?,
            models,
            joints,
            roots,
            shapes,
            radii,
            groups: std::array::from_fn(|_| Batch::default()),
            staging: Vec::with_capacity(LIMIT),
            previous: Vec::with_capacity(LIMIT),
            order,
            sun,
            view,
            mirror,
            root_updates: 0,
            root_bytes: 0,
            changes: 0,
            sent: 0,
            plants: 0,
        })
    }
    pub fn bytes(&self) -> usize {
        forest::leaves::BYTES
            + (self.models.size() + self.roots.size() + self.joints.size() + self.order.size())
                as usize
            + self.cover.as_ref().map_or(0, |c| c.patch.bytes())
    }
    pub fn stats(&self) -> Value {
        let mut levels = [0; LEVELS];
        let mut colour = 0;
        let mut shadow = 0;
        for (i, b) in self.groups.iter().enumerate() {
            let triangles = self.shapes[i].len() / 3;
            colour += triangles * b.colour.len();
            shadow += triangles * b.shadow.len();
            levels[i % LEVELS] += b.colour.len();
        }
        json!({"cover":self.cover.as_ref().map(|c|c.patch.stats()),"roots":self.plants,"drawn":self.staging.len(),"view_lod":levels,
            "view_triangles":colour,"shadow_triangles":shadow,
            "models":self.models.size(),"atlas":forest::leaves::BYTES,"joints":self.joints.size(),"placement_buffer":self.roots.size(),
            "order_buffer":self.order.size(),"root_uploads":self.root_updates,"root_bytes":self.root_bytes,
            "order_writes":self.changes,"order_bytes":self.sent})
    }
    pub fn prepare(
        &mut self,
        queue: &Queue,
        commands: &mut CommandEncoder,
        frame: &Frame<'_>,
        look: lighting::Look,
        mirror: Option<Lens>,
        changed: bool,
    ) -> Result<()> {
        if let Some(c) = &mut self.cover {
            c.patch.prepare(queue, commands, frame, changed);
        }
        let pages = &frame.moving.pages;
        self.plants = pages.iter().map(|p| p.plants.len()).sum();
        ensure!(
            self.plants <= LIMIT,
            "Too many plant roots on resident terrain"
        );
        let plants = || pages.iter().flat_map(|p| p.plants.iter());
        if changed && self.plants > 0 {
            let table = plants().map(|p| p.packed()).collect::<Vec<_>>();
            queue.write_buffer(&self.roots, 0, table.as_flattened());
            self.root_updates += 1;
            self.root_bytes += (table.len() * STRIDE) as u64;
        }
        let sun = Sun::new(look.sun(), frame.focus);
        for (i, p) in plants().enumerate() {
            let (centre, radius) = p.sphere(&self.radii);
            let b = Bounds { centre, radius };
            let visible = b.visible(frame.lens) || mirror.is_some_and(|lens| b.visible(lens));
            let light = sun.covers(b);
            if !visible && !light {
                continue;
            }
            let model = p.model(frame.lens.eye, frame.lens.focal, look.lean);
            let batch = &mut self.groups[model];
            if !visible {
                batch.light.push((i as u32).to_ne_bytes())
            } else if light {
                batch.both.push((i as u32).to_ne_bytes())
            } else {
                batch.scene.push((i as u32).to_ne_bytes())
            }
        }
        self.staging.clear();
        for batch in &mut self.groups {
            batch.append(&mut self.staging);
        }
        if !self.staging.is_empty() && self.staging != self.previous {
            let first = self
                .staging
                .iter()
                .zip(&self.previous)
                .take_while(|(a, b)| a == b)
                .count();
            let changed = &self.staging[first..];
            if !changed.is_empty() {
                self.sent += (changed.len() * 4) as u64;
                self.changes += 1;
                queue.write_buffer(&self.order, first as u64 * 4, changed.as_flattened());
            }
            self.previous.clone_from(&self.staging);
        }
        Ok(())
    }
    fn draw(&self, pass: &mut RenderPass<'_>, pipeline: &Bound, sun: bool) {
        pass.set_pipeline(&pipeline.pass.0);
        pass.set_bind_group(0, &pipeline.pass.1, &[]);
        pass.set_bind_group(1, &pipeline.roots, &[]);
        pass.set_vertex_buffer(0, self.models.slice(..));
        pass.set_vertex_buffer(1, self.order.slice(..));
        for (range, b) in self.shapes.iter().zip(&self.groups) {
            let roots = if sun { &b.shadow } else { &b.colour };
            if !roots.is_empty() {
                pass.draw(range.clone(), roots.clone());
            }
        }
    }
    pub fn shadow(&self, pass: &mut RenderPass<'_>) {
        self.draw(pass, &self.sun, true);
        if let Some(c) = &self.cover {
            c.draw(pass, &c.sun);
        }
    }
    pub fn view(&self, pass: &mut RenderPass<'_>) {
        self.draw(pass, &self.view, false);
        if let Some(c) = &self.cover {
            c.draw(pass, &c.view);
        }
    }
    pub fn mirror(&self, pass: &mut RenderPass<'_>) {
        if let Some(pipe) = &self.mirror {
            self.draw(pass, pipe, false)
        }
        if let Some(c) = &self.cover
            && let Some(pipe) = &c.mirror
        {
            c.draw(pass, pipe);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_roots_are_uploaded_once_and_shadow_only_roots_are_retained() {
        let mut b = Batch::default();
        let mut v = vec![[95; 4]; 2];
        b.both.push([2; 4]);
        b.scene.push([3; 4]);
        b.light.push([1; 4]);
        b.append(&mut v);
        assert_eq!(b.shadow, 2..4);
        assert_eq!(b.colour, 3..5);
        assert_eq!(v[2..], [[1; 4], [2; 4], [3; 4]]);
        b.append(&mut v);
        assert_eq!(b.shadow, 5..5);
        assert_eq!(b.colour, 5..5);
        assert_eq!(v.len(), 5);
    }
    #[test]
    fn shadow_volume_tracks_the_sun_and_keeps_straddling_branches() {
        let focus = V(-18., 57., -71.);
        for light in 0..=2 {
            let v = lighting::Look {
                light,
                ..Default::default()
            }
            .sun();
            let sun = Sun::new(v, focus);
            for (dir, d) in [(sun.right, 26.), (sun.up, 26.), (v, 55.)] {
                for side in [-1.0f32, 1.] {
                    let b = |k: f32| Bounds {
                        centre: focus + dir * (side * (d + k)),
                        radius: 1.,
                    };
                    assert!(sun.covers(b(0.97)));
                    assert!(!sun.covers(b(1.01)));
                }
            }
        }
    }
}
