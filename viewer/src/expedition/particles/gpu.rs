use super::{
    Recipe, Source, Trigger,
    batch::{Batch, JOBS, SLOTS, SPRITE, STRIDE},
};
use crate::{
    gpu::{Frame, MSAA},
    lighting,
    math::{V, X, Y},
    wind::{self, gpu::Air},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::cell::RefCell;
use wgpu::*;

struct Simulation {
    jobs: Buffer,
    image: Buffer,
    program: ComputePipeline,
    bindings: BindGroup,
}
impl Simulation {
    fn new(
        device: &Device,
        shader: &ShaderModule,
        uniform: &Buffer,
        air: &Air,
        readable: bool,
    ) -> Self {
        let allocate = |size: usize, usage: BufferUsages, label| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: BufferUsages::STORAGE | usage,
                mapped_at_creation: false,
            })
        };
        let jobs = allocate(JOBS * STRIDE, BufferUsages::COPY_DST, "Effect sources");
        let image = allocate(
            SLOTS as usize * SPRITE,
            if readable {
                BufferUsages::COPY_SRC
            } else {
                BufferUsages::empty()
            },
            "Particle state",
        );
        let program = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("Reconstruct particles"),
            layout: None,
            module: shader,
            entry_point: Some("simulate_effects"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bindings = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Effect simulation"),
            layout: &program.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                air.map(),
                air.filter(),
                BindGroupEntry {
                    binding: 27,
                    resource: jobs.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 28,
                    resource: image.as_entire_binding(),
                },
            ],
        });
        Self {
            jobs,
            image,
            program,
            bindings,
        }
    }
    fn run(&self, queue: &Queue, commands: &mut CommandEncoder, batch: &Batch) {
        if batch.slots == 0 {
            return;
        }
        queue.write_buffer(&self.jobs, 0, &batch.bytes);
        let mut pass = commands.begin_compute_pass(&ComputePassDescriptor {
            label: Some("Particles"),
            ..Default::default()
        });
        pass.set_pipeline(&self.program);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.dispatch_workgroups(batch.jobs(), 1, 1);
    }
}
pub struct Particles {
    sim: Simulation,
    batch: RefCell<Batch>,
    pass: RenderPipeline,
    view: BindGroup,
}
impl Particles {
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        uniform: &Buffer,
        air: &Air,
        format: TextureFormat,
    ) -> Self {
        Self::with_fragment(device, shader, uniform, air, format, "sprite_colour")
    }
    pub(crate) fn with_fragment(
        device: &Device,
        shader: &ShaderModule,
        uniform: &Buffer,
        air: &Air,
        format: TextureFormat,
        fragment: &str,
    ) -> Self {
        let sim = Simulation::new(device, shader, uniform, air, false);
        let pass = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Transparent effects"),
            layout: None,
            vertex: VertexState {
                module: shader,
                entry_point: Some("sprite_vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: PrimitiveState::default(),
            fragment: Some(FragmentState {
                module: shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::RED | ColorWrites::GREEN | ColorWrites::BLUE,
                })],
            }),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: CompareFunction::LessEqual,
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState {
                count: MSAA,
                ..Default::default()
            },
            multiview: None,
            cache: None,
        });
        let view = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Effect sprites"),
            layout: &pass.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 29,
                    resource: sim.image.as_entire_binding(),
                },
            ],
        });
        Self {
            sim,
            batch: RefCell::default(),
            pass,
            view,
        }
    }
    pub fn prepare(
        &self,
        queue: &Queue,
        commands: &mut CommandEncoder,
        frame: &Frame<'_>,
        enabled: bool,
    ) {
        let mut batch = self.batch.borrow_mut();
        batch.prepare(
            super::get(),
            if enabled { &frame.moving.sources } else { &[] },
            Some(frame.lens),
        );
        self.sim.run(queue, commands, &batch);
    }
    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        let n = self.batch.borrow().slots;
        if n > 0 {
            pass.set_pipeline(&self.pass);
            pass.set_bind_group(0, &self.view, &[]);
            pass.draw(0..6, 0..n);
        }
    }
    #[cfg(feature = "fir-creek")]
    pub(crate) fn active(&self) -> bool {
        self.batch.borrow().slots > 0
    }
    #[cfg(feature = "fir-creek")]
    pub(crate) fn depth(&self, device: &Device, depth: &TextureView) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("Soft ember depth"),
            layout: &self.pass.get_bind_group_layout(1),
            entries: &[BindGroupEntry {
                binding: 5,
                resource: BindingResource::TextureView(depth),
            }],
        })
    }
    pub fn stats(&self) -> Value {
        self.batch.borrow().stats()
    }
}

pub async fn check(recipe: &Recipe) -> Result<()> {
    let adapter = Instance::new(&InstanceDescriptor::from_env_or_default())
        .request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await?;
    let (device, queue) = adapter.request_device(&DeviceDescriptor::default()).await?;
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("Effects lab"),
        source: ShaderSource::Wgsl(crate::gpu::SOURCE.into()),
    });
    let air = Air::new(&device);
    let uniform = device.create_buffer(&BufferDescriptor {
        label: None,
        size: lighting::BYTES,
        usage: BufferUsages::UNIFORM,
        mapped_at_creation: false,
    });
    let sim = Simulation::new(&device, &shader, &uniform, &air, true);
    let staging = device.create_buffer(&BufferDescriptor {
        label: None,
        size: (SLOTS as usize * SPRITE) as u64,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let probe =
        |r: &Recipe, sources: &[Source], w: wind::Weather, tick: u32| -> Result<(Vec<u8>, Value)> {
            let mut batch = Batch::default();
            batch.prepare(r, sources, None);
            let mut stats = batch.stats();
            let size = u64::from(batch.slots) * SPRITE as u64;
            if size == 0 {
                stats["alive"] = json!(0);
                return Ok((vec![], stats));
            }
            let mut encoder = device.create_command_encoder(&Default::default());
            air.update(&queue, w, tick as f32 / 60., V::default(), &[]);
            sim.run(&queue, &mut encoder, &batch);
            encoder.copy_buffer_to_buffer(&sim.image, 0, &staging, 0, size);
            queue.submit([encoder.finish()]);
            let block = staging.slice(0..size);
            let (tx, rx) = std::sync::mpsc::channel();
            block.map_async(MapMode::Read, move |s| {
                let _ = tx.send(s);
            });
            device.poll(PollType::Wait)?;
            rx.recv()??;
            let bytes = block.get_mapped_range().to_vec();
            staging.unmap();
            let mut alive = 0;
            for row in bytes.as_chunks::<SPRITE>().0 {
                let f = |i| f32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap());
                ensure!(
                    (0..16).all(|i: usize| f(i).is_finite()),
                    "Non-finite particle"
                );
                if f(3) > 0. {
                    alive += 1;
                }
            }
            stats["alive"] = json!(alive);
            Ok((bytes, stats))
        };
    let still = wind::Weather::read("calm")?;
    let test = Recipe::read(super::recipe::SAMPLE)?.edit("hearth", "burst", "1")?;
    let mut experiment = test;
    experiment.emitters.retain(|k, _| k == "hearth");
    let e = experiment.emitters.get_mut("hearth").unwrap();
    e.radius_m = 0.;
    e.lift_mps2 = 2.;
    e.speed_mps = [0.; 2];
    e.swirl_m = 0.;
    e.drag_per_s = 0.;
    e.lifetime_ticks = [30, 30];
    e.rate_hz = 0;
    let mark = |elapsed| [Source::fire(X, 1., Trigger::Hearth, 235, elapsed)];
    let (drop, _) = probe(&experiment, &mark(29), still, 29)?;
    ensure!(drop.len() == SPRITE, "Missing test particle");
    let f = |i: usize| f32::from_le_bytes(drop[i * 4..i * 4 + 4].try_into().unwrap());
    let t = 29.5 / 60.;
    ensure!(
        f(0) == 1. && (f(1) - t * t).abs() < 0.0001 && (f(5) - 2. * t).abs() < 0.0001,
        "Ballistic check failed"
    );
    ensure!(
        probe(&experiment, &mark(30), still, 30)?.0.is_empty(),
        "Particle exceeded lifetime"
    );
    let e = experiment.emitters.get_mut("hearth").unwrap();
    e.drag_per_s = 2.;
    e.wind = 1.;
    let gust = wind::Weather {
        velocity_xz: [5., 0.],
        ..still
    };
    let (advected, _) = probe(&experiment, &mark(29), gust, 29)?;
    let x = f32::from_le_bytes(advected[..4].try_into()?);
    ensure!(x > 1.4 && x < 1.8, "Wind is missing from particle motion");
    let mut records = Vec::new();
    let mut prior = None;
    let w = lighting::get().wind;
    for age in [3, 8, 29, 67, 319, 3] {
        let sources = [
            mark(age)[0],
            Source {
                kind: Trigger::Crown,
                axis: Y,
                key: 781,
                scale: 1.,
                at: Y,
                elapsed: age,
            },
            Source::fire(-X, 0.86, Trigger::Brazier, 822, age),
            Source::fire(-Y, 0.7, Trigger::Forge, 914, age),
            Source::fire(Y, 1., Trigger::Steam, 721, age),
            Source {
                kind: Trigger::Body,
                axis: X,
                key: 90,
                scale: 0.78,
                at: Y,
                elapsed: age,
            },
            Source {
                kind: Trigger::Shell,
                axis: -X,
                key: 61,
                scale: 0.78,
                at: Y,
                elapsed: age,
            },
        ];
        let (bytes, mut row) = probe(recipe, &sources, w, age)?;
        row["age_ticks"] = json!(age);
        row["particles_sha256"] = json!(crate::capture::digest(&bytes));
        if age == 3 {
            if let Some(first) = &prior {
                ensure!(first == &bytes, "A seek changed particle state");
            }
            prior = Some(bytes);
        }
        records.push(row);
    }
    println!(
        "{}",
        json!({"adapter":adapter.get_info().name,"recipe":recipe.summary(),"wind":w,"probes":records,"ballistic":true,"wind_x":x,"seek":true})
    );
    Ok(())
}
