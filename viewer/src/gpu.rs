use crate::paint::{Canvas, H, W};
use anyhow::{Context, Result};
use std::sync::Arc;
use wgpu::*;
use winit::window::Window;

pub struct Gpu {
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    cfg: SurfaceConfiguration,
    pipeline: RenderPipeline,
    group: BindGroup,
    texture: Texture,
    pub adapter: String,
}
impl Gpu {
    pub async fn new(window: Arc<Window>) -> Result<Self> {
        let size = window.inner_size();
        let instance = Instance::new(&InstanceDescriptor::from_env_or_default());
        let surface = instance.create_surface(window)?;
        let adapter = instance
            .request_adapter(&RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;
        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?})", info.name, info.backend);
        let (device, queue) = adapter.request_device(&DeviceDescriptor::default()).await?;
        let mut cfg = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context("No surface configuration")?;
        cfg.format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(TextureFormat::is_srgb)
            .context("Expected sRGB output")?;
        cfg.present_mode = PresentMode::AutoNoVsync;
        surface.configure(&device, &cfg);
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("Room canvas"),
            size: Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shader = device.create_shader_module(include_wgsl!("present.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Room presentation"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                targets: &[Some(cfg.format.into())],
                compilation_options: Default::default(),
            }),
            multiview: None,
            cache: None,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&texture.create_view(&Default::default())),
            }],
        });
        Ok(Self {
            surface,
            device,
            queue,
            cfg,
            pipeline,
            group,
            texture,
            adapter: adapter_name,
        })
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            self.cfg.width = w;
            self.cfg.height = h;
            self.surface.configure(&self.device, &self.cfg);
        }
    }
    pub fn present(&mut self, canvas: &Canvas) -> Result<bool> {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.cfg);
                return Ok(false);
            }
            Err(SurfaceError::Timeout) => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let target = frame.texture.create_view(&Default::default());
        self.queue.write_texture(
            self.texture.as_image_copy(),
            &canvas.0,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(W * 4),
                rows_per_image: Some(H),
            },
            self.texture.size(),
        );
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let (w, h) = (self.cfg.width as f32, self.cfg.height as f32);
            let k = (w / W as f32).min(h / H as f32);
            let (pw, ph) = (W as f32 * k, H as f32 * k);
            pass.set_viewport(
                ((w - pw) / 2.).max(0.),
                ((h - ph) / 2.).max(0.),
                pw.min(w),
                ph.min(h),
                0.,
                1.,
            );
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        frame.present();
        Ok(true)
    }
}
