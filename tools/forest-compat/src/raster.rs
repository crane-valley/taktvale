use super::Reference;
use anyhow::Result;
use taktvale_forest_compat::coverage::{HEIGHT as H, Masks, SHADER, WIDTH as W};
use wgpu::*;
impl Reference {
    pub(super) fn coverage(&self, atlas: &TextureView) -> Result<Masks> {
        let device = &self.device;
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("coverage.wgsl"),
            source: ShaderSource::Wgsl(SHADER.into()),
        });
        let format = TextureFormat::Rgba16Float;
        let pipeline = |name, hardware| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("4x coverage"),
                layout: None,
                vertex: VertexState {
                    module: &module,
                    entry_point: Some("screen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: MultisampleState {
                    count: 4,
                    alpha_to_coverage_enabled: hardware,
                    ..Default::default()
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview: None,
                cache: None,
            })
        };
        let copy = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("4x masks"),
            layout: None,
            module: &module,
            entry_point: Some("read_masks"),
            compilation_options: Default::default(),
            cache: None,
        });
        let group = |raster: &RenderPipeline| {
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &raster.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(atlas),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&self.tile(1)),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::Sampler(&self.tile(8)),
                    },
                ],
            })
        };
        let hardware = pipeline("alpha", true);
        let controlled = pipeline("controlled", false);
        let a = group(&hardware);
        let b = group(&controlled);
        let surface = device
            .create_texture(&TextureDescriptor {
                label: Some("Coverage"),
                size: Extent3d {
                    width: W,
                    height: H,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 4,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let size = u64::from(W * H * 4);
        let masks = device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let copy_group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &copy.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(&surface),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: masks.as_entire_binding(),
                },
            ],
        });
        let mut cmd = device.create_command_encoder(&Default::default());
        {
            let mut pass = cmd.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &surface,
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            for (y, pipe, bind) in [(0, &hardware, &a), (H / 2, &controlled, &b)] {
                pass.set_scissor_rect(0, y, W, H / 2);
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        {
            let mut pass = cmd.begin_compute_pass(&Default::default());
            pass.set_pipeline(&copy);
            pass.set_bind_group(0, &copy_group, &[]);
            pass.dispatch_workgroups(W / 8, H / 8, 1);
        }
        let target = self.staging(size);
        cmd.copy_buffer_to_buffer(&masks, 0, &target, 0, size);
        let bytes = self.read(cmd, target)?;
        Masks::from_readback(&bytes)
    }
}
