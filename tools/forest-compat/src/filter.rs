use super::Reference;
use anyhow::Result;
use taktvale_forest_compat::gradient::{self, Samples};
use wgpu::{util::DeviceExt, *};

impl Reference {
    pub(super) fn gradients(&self) -> Result<Samples> {
        let d = &self.device;
        let tex = d.create_texture_with_data(
            &self.queue,
            &TextureDescriptor {
                label: Some("Uniform alpha per mip"),
                size: Extent3d {
                    width: gradient::SIDE,
                    height: gradient::SIDE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: gradient::MIPS,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Bc3RgbaUnormSrgb,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            util::TextureDataOrder::LayerMajor,
            &gradient::chain(),
        );
        let view = tex.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        let pipe = d.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("Explicit gradients"),
            layout: None,
            module: &d.create_shader_module(ShaderModuleDescriptor {
                label: Some("gradient.wgsl"),
                source: ShaderSource::Wgsl(gradient::SHADER.into()),
            }),
            entry_point: Some("footprint"),
            compilation_options: Default::default(),
            cache: None,
        });
        let size = gradient::BYTES as u64;
        let values = d.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::COPY_SRC | BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let group = d.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: values.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&self.tile(1)),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(&self.tile(2)),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&self.tile(8)),
                },
            ],
        });
        let mut cmd = d.create_command_encoder(&Default::default());
        {
            let mut pass = cmd.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(gradient::COLUMNS / 32, gradient::ROWS, 1);
        }
        let out = self.staging(size);
        cmd.copy_buffer_to_buffer(&values, 0, &out, 0, size);
        Samples::decode(&self.read(cmd, out)?)
    }
}
