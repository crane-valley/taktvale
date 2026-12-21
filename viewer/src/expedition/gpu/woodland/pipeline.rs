use super::*;
use crate::gpu::MSAA;
fn tex(
    n: u32,
    dimension: TextureViewDimension,
    sample_type: TextureSampleType,
    ms: bool,
) -> BindGroupLayoutEntry {
    let visibility = if n == 25 {
        ShaderStages::VERTEX
    } else {
        ShaderStages::FRAGMENT
    };
    BindGroupLayoutEntry {
        binding: n,
        visibility,
        ty: BindingType::Texture {
            sample_type,
            view_dimension: dimension,
            multisampled: ms,
        },
        count: None,
    }
}
fn samp(n: u32, kind: SamplerBindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding: n,
        visibility: if n == 26 {
            ShaderStages::VERTEX
        } else {
            ShaderStages::FRAGMENT
        },
        ty: BindingType::Sampler(kind),
        count: None,
    }
}
fn uniform(n: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding: n,
        visibility: ShaderStages::VERTEX_FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub struct Programs {
    pub module: ShaderModule,
    pub lens: BindGroupLayout,
    pub depth: BindGroupLayout,
    pub layers: BindGroupLayout,
    pub screen: BindGroupLayout,
    pub light: BindGroupLayout,
    pub scene: RenderPipeline,
    pub shadow: RenderPipeline,
    pub reflection: RenderPipeline,
    pub sky: RenderPipeline,
    pub sky_reflection: RenderPipeline,
    pub transfer: BindGroupLayout,
    pub ground: RenderPipeline,
    pub gather: RenderPipeline,
    pub return_light: RenderPipeline,
    pub beams: RenderPipeline,
    pub finish: RenderPipeline,
    pub film: RenderPipeline,
    pub focus: RenderPipeline,
}
impl Programs {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let filtered = TextureSampleType::Float { filterable: true };
        let d2 = TextureViewDimension::D2;
        let array = TextureViewDimension::D2Array;
        let filter = SamplerBindingType::Filtering;
        let bind = |entries: &[BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("Fir Creek"),
                entries,
            })
        };
        let depth = bind(&[
            uniform(0),
            samp(2, filter),
            tex(25, TextureViewDimension::D3, filtered, false),
            samp(26, filter),
        ]);
        let lens = bind(&[
            uniform(0),
            tex(1, d2, filtered, false),
            samp(2, filter),
            tex(3, array, TextureSampleType::Depth, false),
            samp(4, SamplerBindingType::Comparison),
            tex(5, d2, filtered, false),
            samp(6, filter),
            tex(7, array, TextureSampleType::Depth, false),
            tex(25, TextureViewDimension::D3, filtered, false),
            samp(26, filter),
        ]);
        let layers = bind(&[
            tex(0, array, filtered, false),
            tex(1, array, filtered, false),
            tex(2, array, filtered, false),
            uniform(3),
        ]);
        let transfer = bind(&[tex(0, d2, filtered, false)]);
        let light = bind(&[
            tex(4, d2, filtered, false),
            tex(5, d2, TextureSampleType::Depth, true),
        ]);
        let screen = bind(&[
            tex(4, d2, filtered, false),
            tex(5, d2, TextureSampleType::Depth, true),
            tex(6, d2, filtered, false),
            tex(7, d2, filtered, false),
        ]);
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Fir Creek"),
            source: ShaderSource::Wgsl(SOURCE.into()),
        });
        let make = |vertex: &str,
                    fragment: &str,
                    groups: &[&BindGroupLayout],
                    samples: u32,
                    output: Option<TextureFormat>| {
            let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some(vertex),
                bind_group_layouts: groups,
                push_constant_ranges: &[],
            });
            let point =
                vertex_attr_array![0=>Float32x3,1=>Snorm8x4,2=>Snorm8x4,3=>Float32x2,4=>Snorm16x4];
            let instance = vertex_attr_array![5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4];
            let buffers = [
                VertexBufferLayout {
                    array_stride: crate::forest_pack::STRIDE as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &point,
                },
                VertexBufferLayout {
                    array_stride: 64,
                    step_mode: VertexStepMode::Instance,
                    attributes: &instance,
                },
            ];
            let geometry = vertex == "model";
            let mask = fragment == "shade";
            let shadow = output.is_none();
            let colours = [output.map(|format| ColorTargetState {
                format,
                blend: None,
                write_mask: ColorWrites::ALL,
            })];
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&layout),
                vertex: VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: if geometry { &buffers } else { &[] },
                    compilation_options: Default::default(),
                },
                primitive: PrimitiveState::default(),
                depth_stencil: (vertex != "fullscreen").then_some(DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: geometry,
                    depth_compare: CompareFunction::LessEqual,
                    stencil: StencilState::default(),
                    bias: if shadow {
                        DepthBiasState {
                            constant: 2,
                            slope_scale: 1.7,
                            clamp: 0.,
                        }
                    } else {
                        DepthBiasState::default()
                    },
                }),
                multisample: MultisampleState {
                    count: samples,
                    alpha_to_coverage_enabled: mask && samples > 1,
                    ..Default::default()
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: if shadow { &[] } else { &colours },
                    compilation_options: Default::default(),
                }),
                multiview: None,
                cache: None,
            })
        };
        let scene = make(
            "model",
            "shade",
            &[&lens, &layers, &transfer],
            MSAA,
            Some(HDR),
        );
        let reflection = make("model", "shade", &[&lens, &layers, &transfer], 1, Some(HDR));
        let sky = make("sky_vertex", "sky_colour", &[&lens], MSAA, Some(HDR));
        let sky_reflection = make("sky_vertex", "sky_colour", &[&lens], 1, Some(HDR));
        let shadow = make("model", "occlude", &[&depth, &layers], 1, None);
        let ground = make(
            "fullscreen",
            "bounce_source",
            &[&lens, &layers],
            1,
            Some(HDR),
        );
        let gather = make(
            "fullscreen",
            "gather",
            &[&lens, &layers, &transfer],
            1,
            Some(HDR),
        );
        let return_light = make(
            "fullscreen",
            "return_light",
            &[&lens, &layers, &transfer],
            1,
            Some(HDR),
        );
        let beams = make("fullscreen", "scatter", &[&lens, &light], 1, Some(HDR));
        let finish = make("fullscreen", "develop", &[&lens, &screen], 1, Some(format));
        let film = make("fullscreen", "develop", &[&lens, &screen], 1, Some(HDR));
        let focus = make(
            "fullscreen",
            "focus_lens",
            &[&lens, &light],
            1,
            Some(format),
        );
        Self {
            film,
            focus,
            module,
            lens,
            depth,
            layers,
            screen,
            light,
            scene,
            shadow,
            reflection,
            sky,
            sky_reflection,
            beams,
            finish,
            transfer,
            ground,
            gather,
            return_light,
        }
    }
}
