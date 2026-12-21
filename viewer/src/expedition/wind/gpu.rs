use super::{Gust, LAYERS, SIDE, Volume, Weather};
use crate::math::V;
use std::cell::{Cell, RefCell};
use wgpu::*;

pub struct Air {
    texture: Texture,
    view: TextureView,
    sampler: Sampler,
    field: RefCell<Volume>,
    uploads: Cell<u64>,
}
impl Air {
    pub fn new(device: &Device) -> Self {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("World wind"),
            size: Extent3d {
                width: SIDE as u32,
                height: LAYERS as u32,
                depth_or_array_layers: SIDE as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format: TextureFormat::Rgba8Snorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("Trilinear velocity"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        Self {
            texture,
            view,
            sampler,
            field: RefCell::new(Volume::default()),
            uploads: Cell::default(),
        }
    }
    pub fn map(&self) -> BindGroupEntry<'_> {
        BindGroupEntry {
            binding: 25,
            resource: BindingResource::TextureView(&self.view),
        }
    }
    pub fn filter(&self) -> BindGroupEntry<'_> {
        BindGroupEntry {
            binding: 26,
            resource: BindingResource::Sampler(&self.sampler),
        }
    }
    pub fn update(
        &self,
        queue: &Queue,
        w: Weather,
        t: f32,
        focus: V,
        attacks: &[Gust],
    ) -> std::cell::Ref<'_, Volume> {
        if self.field.borrow_mut().refresh(w, t, focus, attacks) {
            queue.write_texture(
                self.texture.as_image_copy(),
                self.field.borrow().data.as_flattened(),
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIDE as u32 * 4),
                    rows_per_image: Some(LAYERS as u32),
                },
                self.texture.size(),
            );
            self.uploads.set(self.uploads.get() + 1);
        }
        self.field.borrow()
    }
    pub fn stats(&self) -> serde_json::Value {
        let mut v = self.field.borrow().record();
        v["uploads"] = serde_json::json!(self.uploads.get());
        v
    }
}

const PROBE: &str = concat!(
    include_str!("../wind.wgsl"),
    r#"
struct Probe { at:vec4f, centre:vec4f }
@group(0) @binding(0) var<storage,read> points:array<Probe>;
@group(0) @binding(1) var<storage,read_write> winds:array<vec4f>;
@compute @workgroup_size(32)
fn measure(@builtin(global_invocation_id) id:vec3u){
    if id.x>=arrayLength(&points){return;}
    let q=points[id.x];
    winds[id.x]=air_at(q.at.xyz,q.centre.xyz);
}
"#
);
pub async fn check(weather: Weather) -> anyhow::Result<()> {
    use anyhow::ensure;
    use wgpu::util::{BufferInitDescriptor, DeviceExt};
    let adapter = Instance::new(&InstanceDescriptor::from_env_or_default())
        .request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await?;
    let (device, queue) = adapter.request_device(&DeviceDescriptor::default()).await?;
    let air = Air::new(&device);
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("Probe wind"),
        source: ShaderSource::Wgsl(PROBE.into()),
    });
    let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("Trilinear samples"),
        layout: None,
        module: &shader,
        entry_point: Some("measure"),
        compilation_options: Default::default(),
        cache: None,
    });
    let mut max_diff = [0f32; 4];
    let mut tested = 0;
    for i in 0..4 {
        let centre = [
            V(-4.71, 1.29, 64.21),
            V(81., 0., -41.7),
            V(85., 0.04, 14.),
            V(-71.49, 17.31, 12.5),
        ][i];
        let pulse = [
            Gust::wave("contact", centre, 1.8, 3., 11.),
            Gust::jet(
                "blade",
                centre + V(1., 0.2, 1.),
                V(1., -0.31, 0.53),
                2.5,
                9.,
            ),
        ];
        let sources = if i < 2 { &[][..] } else { &pulse[..] };
        let t = 6.23 + i as f32;
        air.update(&queue, weather, t, centre, sources);
        let grid = air.update(&queue, weather, t, centre, sources);
        let mut bytes = Vec::new();
        let mut reference = Vec::new();
        for z in -6..=6 {
            for x in -9i32..=9 {
                for h in [-3.1, 0.2, 1.78, 3.51, 12.23] {
                    let step = if x.abs() < 5 { 0.47 } else { 3.375 };
                    let p = centre + V(x as f32 * step, h, z as f32 * step);
                    reference.push(grid.sample(p));
                    for v in [p, centre] {
                        for k in [v.0, v.1, v.2, 0.] {
                            bytes.extend(k.to_ne_bytes());
                        }
                    }
                }
            }
        }
        let src = device.create_buffer_init(&BufferInitDescriptor {
            label: None,
            contents: &bytes,
            usage: BufferUsages::STORAGE,
        });
        let size = (reference.len() * 16) as u64;
        let buffer = |usage| {
            device.create_buffer(&BufferDescriptor {
                label: None,
                usage,
                size,
                mapped_at_creation: false,
            })
        };
        let dst = buffer(BufferUsages::COPY_SRC | BufferUsages::STORAGE);
        let staging = buffer(BufferUsages::COPY_DST | BufferUsages::MAP_READ);
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: src.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: dst.as_entire_binding(),
                },
                air.map(),
                air.filter(),
            ],
        });
        let mut cmd = device.create_command_encoder(&Default::default());
        {
            let mut pass = cmd.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups((reference.len() as u32).div_ceil(32), 1, 1);
        }
        cmd.copy_buffer_to_buffer(&dst, 0, &staging, 0, size);
        queue.submit([cmd.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        staging.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(PollType::Wait)?;
        rx.recv()??;
        for (v, expected) in staging
            .slice(..)
            .get_mapped_range()
            .as_chunks::<16>()
            .0
            .iter()
            .zip(&reference)
        {
            for j in 0..4 {
                let e = (f32::from_ne_bytes(v[j * 4..j * 4 + 4].try_into()?) - expected[j]).abs();
                ensure!(e.is_finite(), "Non-finite wind sample");
                max_diff[j] = max_diff[j].max(e);
            }
            tested += 1;
        }
        staging.unmap();
    }
    let expected = if !weather.still() {
        4
    } else if weather.attack_gain == 0. {
        1
    } else {
        3
    };
    println!(
        "{}",
        serde_json::json!({"adapter":adapter.get_info().name,"wind":weather,"probes":tested,"max_error":max_diff,"grid":air.stats()})
    );
    ensure!(
        air.uploads.get() == expected
            && max_diff[..3].iter().all(|&n| n <= 0.28)
            && max_diff[3] <= 0.021,
        "CPU and GPU wind disagree"
    );
    Ok(())
}
