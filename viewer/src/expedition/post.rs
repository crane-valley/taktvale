use crate::{
    gpu::{MSAA, attachment},
    lighting::Post,
};
use wgpu::*;

pub const HDR: TextureFormat = TextureFormat::Rgba16Float;
const AIR: TextureFormat = TextureFormat::Rgba16Float;

fn down(size: Extent3d, div: u32) -> Extent3d {
    Extent3d {
        width: size.width.div_ceil(div),
        height: size.height.div_ceil(div),
        depth_or_array_layers: 1,
    }
}
fn area(size: Extent3d) -> u64 {
    u64::from(size.width) * u64::from(size.height)
}

pub fn storage(size: Extent3d) -> u64 {
    let colour = (1 + u64::from(MSAA)) * area(size);
    let glow = 3 * area(down(size, 4)) + 2 * area(down(size, 8));
    (colour + glow) * 8 + area(down(size, 2)) * 8
}

struct Filter {
    occlusion: RenderPipeline,
    high: RenderPipeline,
    horizontal: RenderPipeline,
    vertical: RenderPipeline,
    composite: RenderPipeline,
}

impl Filter {
    fn new(device: &Device, shader: &ShaderModule, display: TextureFormat) -> Self {
        let pipeline = |name: &str, format: TextureFormat, count: u32| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(name),
                layout: None,
                vertex: VertexState {
                    module: shader,
                    entry_point: Some("screen"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState {
                    count,
                    ..Default::default()
                },
                fragment: Some(FragmentState {
                    module: shader,
                    entry_point: Some(name),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                cache: None,
                multiview: None,
            })
        };
        Self {
            occlusion: pipeline("ambient_occlusion", AIR, 1),
            high: pipeline("bright_pass", HDR, 1),
            horizontal: pipeline("horizontal", HDR, 1),
            vertical: pipeline("vertical", HDR, 1),
            composite: pipeline("composite", display, MSAA),
        }
    }
}

struct Step {
    input: BindGroup,
    target: TextureView,
}
impl Step {
    fn render(&self, encoder: &mut CommandEncoder, pipeline: &RenderPipeline) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Screen filter"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.target,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.input, &[]);
        pass.draw(0..3, 0..1);
    }
}

pub struct Targets {
    pub samples: TextureView,
    pub scene: TextureView,
    occlusion: Step,
    high: Step,
    h1: Step,
    v1: Step,
    h2: Step,
    v2: Step,
    final_pass: BindGroup,
}

impl Targets {
    fn new(
        device: &Device,
        p: &Filter,
        uniform: &Buffer,
        depth: &TextureView,
        shadow: &TextureView,
        size: Extent3d,
    ) -> Self {
        let texture = |f: TextureFormat, div: u32| {
            attachment(
                device,
                down(size, div),
                f,
                1,
                TextureUsages::TEXTURE_BINDING,
            )
            .create_view(&Default::default())
        };
        let samples = attachment(device, size, HDR, MSAA, TextureUsages::empty())
            .create_view(&Default::default());
        let scene = texture(HDR, 1);
        let sampler = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let group = |pipe: &RenderPipeline, entries: &[BindGroupEntry]| {
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipe.get_bind_group_layout(0),
                entries,
            })
        };
        let occlusion = Step {
            input: group(
                &p.occlusion,
                &[
                    BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(shadow),
                    },
                    BindGroupEntry {
                        binding: 13,
                        resource: BindingResource::TextureView(depth),
                    },
                ],
            ),
            target: texture(AIR, 2),
        };
        let glow = |pipe: &RenderPipeline, source: &TextureView, div: u32| Step {
            input: group(
                pipe,
                &[
                    BindGroupEntry {
                        binding: 12,
                        resource: BindingResource::TextureView(source),
                    },
                    BindGroupEntry {
                        binding: 14,
                        resource: BindingResource::Sampler(&sampler),
                    },
                ],
            ),
            target: texture(HDR, div),
        };
        let high = glow(&p.high, &scene, 4);
        let h1 = glow(&p.horizontal, &high.target, 4);
        let v1 = glow(&p.vertical, &h1.target, 4);
        let h2 = glow(&p.horizontal, &v1.target, 8);
        let v2 = glow(&p.vertical, &h2.target, 8);
        let final_pass = group(
            &p.composite,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(shadow),
                },
                BindGroupEntry {
                    binding: 12,
                    resource: BindingResource::TextureView(&scene),
                },
                BindGroupEntry {
                    binding: 13,
                    resource: BindingResource::TextureView(depth),
                },
                BindGroupEntry {
                    binding: 14,
                    resource: BindingResource::Sampler(&sampler),
                },
                BindGroupEntry {
                    binding: 15,
                    resource: BindingResource::TextureView(&occlusion.target),
                },
                BindGroupEntry {
                    binding: 16,
                    resource: BindingResource::TextureView(&v2.target),
                },
                BindGroupEntry {
                    binding: 17,
                    resource: BindingResource::TextureView(&v1.target),
                },
            ],
        );
        Self {
            samples,
            scene,
            occlusion,
            high,
            h1,
            v1,
            h2,
            v2,
            final_pass,
        }
    }
}

pub struct Effects {
    pipes: Filter,
    pub targets: Targets,
}
impl Effects {
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        format: TextureFormat,
        uniform: &Buffer,
        depth: &TextureView,
        shadow: &TextureView,
        size: Extent3d,
    ) -> Self {
        let pipes = Filter::new(device, shader, format);
        let targets = Targets::new(device, &pipes, uniform, depth, shadow, size);
        Self { pipes, targets }
    }
    pub fn resize(
        &mut self,
        device: &Device,
        uniform: &Buffer,
        depth: &TextureView,
        shadow: &TextureView,
        size: Extent3d,
    ) {
        self.targets = Targets::new(device, &self.pipes, uniform, depth, shadow, size);
    }
    pub fn filter(&self, encoder: &mut CommandEncoder, mode: Post) {
        let p = &self.pipes;
        let t = &self.targets;
        if matches!(mode, Post::On | Post::Occlusion | Post::Shafts) {
            t.occlusion.render(encoder, &p.occlusion);
        }
        if matches!(mode, Post::On | Post::Bloom) {
            t.high.render(encoder, &p.high);
            t.h1.render(encoder, &p.horizontal);
            t.v1.render(encoder, &p.vertical);
            t.h2.render(encoder, &p.horizontal);
            t.v2.render(encoder, &p.vertical);
        }
    }
    pub fn composite(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.pipes.composite);
        pass.set_bind_group(0, &self.targets.final_pass, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allocations_round_up_at_each_level() {
        let pixel = Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        };
        assert_eq!(storage(pixel), 88);
        let wide = Extent3d {
            width: 1921,
            height: 1081,
            ..pixel
        };
        assert_eq!(down(wide, 8).width, 241);
        assert_eq!(down(wide, 4).height, 271);
        assert_eq!(
            storage(Extent3d {
                width: 1280,
                height: 720,
                ..pixel
            }),
            40_320_000
        );
    }
}
