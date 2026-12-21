//! Composite the unmodified 16:9 player image and a glyph atlas directly on the GPU.
use super::*;
pub const SCREEN: [u32; 2] = [1600, 960];

pub struct Board {
    pub gpu: Gpu,
    image: Texture,
    view: TextureView,
    pipeline: RenderPipeline,
    layout: BindGroup,
    offscreen: Option<RenderPipeline>,
}

fn composite(
    device: &Device,
    shader: &ShaderModule,
    layout: &PipelineLayout,
    format: TextureFormat,
) -> RenderPipeline {
    let attrs = vertex_attr_array![0=>Float32x2,1=>Float32x2,2=>Float32x4];
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("Studio composition"),
        layout: Some(layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("ui_vertex"),
            compilation_options: Default::default(),
            buffers: &[VertexBufferLayout {
                array_stride: 32,
                step_mode: VertexStepMode::Vertex,
                attributes: &attrs,
            }],
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("ui_fragment"),
            compilation_options: Default::default(),
            targets: &[Some(ColorTargetState {
                format,
                blend: Some(BlendState::ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })],
        }),
        primitive: PrimitiveState::default(),
        depth_stencil: None,
        multisample: MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}
impl Board {
    pub fn open(
        window: Option<Arc<Window>>,
        geometry: &Mesh,
        atlas: &[u8],
        side: u32,
    ) -> Result<Self> {
        let gpu = pollster::block_on(Gpu::open(window, geometry, [W, H], true))?;
        let device = &gpu.device;
        let image = attachment(
            device,
            gpu.targets.size,
            OFFSCREEN,
            1,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        );
        let view = image.create_view(&Default::default());
        let size = Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        };
        let font = device.create_texture(&TextureDescriptor {
            label: Some("Studio glyphs"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::R8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            font.as_image_copy(),
            atlas,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(side),
                rows_per_image: None,
            },
            size,
        );
        let text = font.create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let slot = |binding, ty| BindGroupLayoutEntry {
            binding,
            ty,
            visibility: ShaderStages::FRAGMENT,
            count: None,
        };
        let tex = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        };
        let group = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                slot(0, tex),
                slot(1, tex),
                slot(2, BindingType::Sampler(SamplerBindingType::Filtering)),
            ],
        });
        let layout = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &group,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&text),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&group],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Studio"),
            source: ShaderSource::Wgsl(include_str!("panel.wgsl").into()),
        });
        let format = gpu.surface.as_ref().map_or(OFFSCREEN, |(_, s)| s.format);
        let pipeline = composite(device, &shader, &pipeline_layout, format);
        let offscreen =
            (format != OFFSCREEN).then(|| composite(device, &shader, &pipeline_layout, OFFSCREEN));
        Ok(Self {
            gpu,
            image,
            view,
            pipeline,
            layout,
            offscreen,
        })
    }
    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some((surface, config)) = &mut self.gpu.surface
            && width > 0
            && height > 0
        {
            config.width = width;
            config.height = height;
            surface.configure(&self.gpu.device, config);
        }
    }
    fn draw(
        &self,
        frame: &Frame<'_>,
        ui: &[u8],
        target: &TextureView,
        save: bool,
    ) -> Result<CommandEncoder> {
        let mut encoder = self.gpu.draw(frame, &self.view, save)?;
        let buffer = vertex_buffer(&self.gpu.device, ui);
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Studio interface"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        let pipeline = if save {
            self.offscreen.as_ref().unwrap_or(&self.pipeline)
        } else {
            &self.pipeline
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.layout, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..(ui.len() / 32) as u32, 0..1);
        drop(pass);
        Ok(encoder)
    }
    pub fn present(&self, frame: &Frame<'_>, ui: &[u8]) -> Result<bool> {
        let (surface, config) = self
            .gpu
            .surface
            .as_ref()
            .context("Missing studio surface")?;
        let output = match surface.get_current_texture() {
            Ok(image) => image,
            Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                surface.configure(&self.gpu.device, config);
                return Ok(false);
            }
            Err(SurfaceError::Timeout) => return Ok(false),
            Err(other) => return Err(other.into()),
        };
        let view = output.texture.create_view(&Default::default());
        self.gpu
            .queue
            .submit([self.draw(frame, ui, &view, false)?.finish()]);
        output.present();
        Ok(true)
    }
    pub fn pixels(&self, frame: &Frame<'_>, ui: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
        let [width, height] = SCREEN;
        let image = attachment(
            &self.gpu.device,
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            OFFSCREEN,
            1,
            TextureUsages::COPY_SRC,
        );
        let v = image.create_view(&Default::default());
        let board = self.gpu.readback(&image, self.draw(frame, ui, &v, true)?)?;
        let scene = self.gpu.readback(
            &self.image,
            self.gpu.device.create_command_encoder(&Default::default()),
        )?;
        Ok((board, scene))
    }
}
