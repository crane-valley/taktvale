use crate::{
    format::attribute,
    gpu::{Gpu, Program, RootLayout, SetLayout, fault, lock},
    pass::Key,
};
use ash::vk;
use std::sync::Arc;
use taktvale_gpu::*;

pub struct Layout {
    pub slots: Vec<Slot>,
    pub set: SetLayout,
}
pub struct Root {
    pub layout: RootLayout,
    pub groups: [bool; GROUPS],
    pub data: DrawData,
}

pub fn kind(binding: &Binding) -> vk::DescriptorType {
    use vk::DescriptorType as T;
    match binding {
        Binding::Constant { .. } => T::UNIFORM_BUFFER,
        Binding::Storage { .. } | Binding::StorageWrite { .. } => T::STORAGE_BUFFER,
        Binding::TextureWrite { .. } => T::STORAGE_IMAGE,
        Binding::Sampled { .. } => T::SAMPLED_IMAGE,
        Binding::PixelInput { .. } => T::INPUT_ATTACHMENT,
        Binding::Sampler(_) => T::SAMPLER,
    }
}
pub fn number(slot: &Slot) -> u32 {
    slot.register as u32 + slot.binding.class().shift()
}

fn stages(s: Stages) -> vk::ShaderStageFlags {
    let mut out = vk::ShaderStageFlags::empty();
    for (ours, theirs) in [
        (Stages::VERTEX, vk::ShaderStageFlags::VERTEX),
        (Stages::FRAGMENT, vk::ShaderStageFlags::FRAGMENT),
        (Stages::COMPUTE, vk::ShaderStageFlags::COMPUTE),
    ] {
        if s.contains(ours) {
            out |= theirs
        }
    }
    out
}
fn compare(c: Compare) -> vk::CompareOp {
    match c {
        Compare::Always => vk::CompareOp::ALWAYS,
        Compare::Less => vk::CompareOp::LESS,
        Compare::LessEqual => vk::CompareOp::LESS_OR_EQUAL,
        Compare::Equal => vk::CompareOp::EQUAL,
        Compare::GreaterEqual => vk::CompareOp::GREATER_OR_EQUAL,
        Compare::Greater => vk::CompareOp::GREATER,
    }
}

impl Gpu {
    fn sampler(&self, desc: SamplerDesc) -> Result<vk::Sampler> {
        let mut known = lock(&self.samplers);
        if let Some(s) = known.get(&desc) {
            return Ok(*s);
        }
        let filter = |f| match f {
            Filter::Nearest => vk::Filter::NEAREST,
            Filter::Linear => vk::Filter::LINEAR,
        };
        let address = match desc.address {
            Address::Clamp => vk::SamplerAddressMode::CLAMP_TO_EDGE,
            Address::Repeat => vk::SamplerAddressMode::REPEAT,
        };
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(filter(desc.filter))
            .min_filter(filter(desc.filter))
            .mipmap_mode(match desc.mips {
                Filter::Nearest => vk::SamplerMipmapMode::NEAREST,
                Filter::Linear => vk::SamplerMipmapMode::LINEAR,
            })
            .address_mode_u(address)
            .address_mode_v(address)
            .address_mode_w(address)
            .anisotropy_enable(desc.anisotropy > 1)
            .max_anisotropy(desc.anisotropy as f32)
            .compare_enable(desc.compare.is_some())
            .compare_op(desc.compare.map_or(vk::CompareOp::ALWAYS, compare))
            .max_lod(vk::LOD_CLAMP_NONE);
        self.count();
        // SAFETY: The structure outlives the call.
        let made = unsafe { self.device.create_sampler(&info, None) };
        let sampler = made.map_err(|e| fault("sampler", e))?;
        known.insert(desc, sampler);
        Ok(sampler)
    }
}

pub fn layout(gpu: &Arc<Gpu>, desc: &GroupLayoutDesc) -> Result<Layout> {
    let samplers = desc
        .slots
        .iter()
        .map(|s| match s.binding {
            Binding::Sampler(d) => Ok(vec![gpu.sampler(d)?]),
            _ => Ok(vec![]),
        })
        .collect::<Result<Vec<_>>>()?;
    let bindings: Vec<_> = desc
        .slots
        .iter()
        .zip(&samplers)
        .map(|(slot, samplers)| {
            let b = vk::DescriptorSetLayoutBinding::default()
                .binding(number(slot))
                .descriptor_type(kind(&slot.binding))
                .descriptor_count(1)
                .stage_flags(stages(slot.stages));
            if samplers.is_empty() {
                b
            } else {
                b.immutable_samplers(samplers)
            }
        })
        .collect();
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
    // SAFETY: Every structure outlives the call.
    let made = unsafe { gpu.device.create_descriptor_set_layout(&info, None) };
    Ok(Layout {
        slots: desc.slots.to_vec(),
        set: SetLayout::new(gpu, desc.name, made)?,
    })
}
pub fn range_layout(gpu: &Arc<Gpu>) -> Result<SetLayout> {
    let binding = [vk::DescriptorSetLayoutBinding::default()
        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
        .descriptor_count(1)
        .stage_flags(stages(Stages::GRAPHICS | Stages::COMPUTE))];
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding);
    // SAFETY: Every structure outlives the call.
    let made = unsafe { gpu.device.create_descriptor_set_layout(&info, None) };
    SetLayout::new(gpu, "per-draw data", made)
}

pub fn root(
    gpu: &Arc<Gpu>,
    name: &str,
    groups: [Option<&Layout>; GROUPS],
    (empty, range): (&SetLayout, &SetLayout),
    data: DrawData,
) -> Result<Root> {
    let mut sets: Vec<_> = groups
        .iter()
        .map(|g| g.map_or(empty.raw, |g| g.set.raw))
        .collect();
    let mut inline = vec![];
    match data {
        DrawData::None => {}
        DrawData::Inline { bytes, stages: s } => inline.push(vk::PushConstantRange {
            stage_flags: stages(s),
            offset: 0,
            size: bytes,
        }),
        DrawData::Range { .. } => sets.push(range.raw),
    }
    let info = vk::PipelineLayoutCreateInfo::default()
        .set_layouts(&sets)
        .push_constant_ranges(&inline);
    // SAFETY: Every structure outlives the call.
    let made = unsafe { gpu.device.create_pipeline_layout(&info, None) };
    Ok(Root {
        layout: RootLayout::new(gpu, name, made)?,
        groups: groups.map(|g| g.is_some()),
        data,
    })
}
pub fn inline_stages(data: DrawData) -> vk::ShaderStageFlags {
    stages(data.stages())
}

struct Module<'a> {
    gpu: &'a Gpu,
    raw: vk::ShaderModule,
}
impl<'a> Module<'a> {
    fn new(gpu: &'a Gpu, shader: &Shader) -> Result<Self> {
        let (words, rest) = shader.code.as_chunks::<4>();
        if !rest.is_empty() {
            return Err(Error::invalid(format!("{} is no SPIR-V", shader.name)));
        }
        let words: Vec<u32> = words.iter().map(|w| u32::from_le_bytes(*w)).collect();
        let info = vk::ShaderModuleCreateInfo::default().code(&words);
        // SAFETY: The words outlive the call.
        let raw = unsafe { gpu.device.create_shader_module(&info, None) }
            .map_err(|e| fault(shader.name, e))?;
        gpu.name(raw, shader.name);
        Ok(Self { gpu, raw })
    }
    fn stage(&self, stage: vk::ShaderStageFlags) -> vk::PipelineShaderStageCreateInfo<'static> {
        vk::PipelineShaderStageCreateInfo::default()
            .stage(stage)
            .module(self.raw)
            .name(c"main")
    }
}
impl Drop for Module<'_> {
    fn drop(&mut self) {
        // SAFETY: Pipelines do not need the module that they were made from.
        unsafe { self.gpu.device.destroy_shader_module(self.raw, None) }
    }
}

fn blend(b: Option<Blend>) -> vk::PipelineColorBlendAttachmentState {
    let all = vk::ColorComponentFlags::RGBA;
    let Some(b) = b else {
        return vk::PipelineColorBlendAttachmentState::default().color_write_mask(all);
    };
    let factor = |f| match f {
        Factor::Zero => vk::BlendFactor::ZERO,
        Factor::One => vk::BlendFactor::ONE,
        Factor::SrcAlpha => vk::BlendFactor::SRC_ALPHA,
        Factor::OneMinusSrcAlpha => vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        Factor::DstAlpha => vk::BlendFactor::DST_ALPHA,
        Factor::OneMinusDstAlpha => vk::BlendFactor::ONE_MINUS_DST_ALPHA,
    };
    let one = vk::BlendFactor::ONE;
    let op = |o| match o {
        BlendOp::Add { src, dst } => (vk::BlendOp::ADD, factor(src), factor(dst)),
        BlendOp::Min => (vk::BlendOp::MIN, one, one),
        BlendOp::Max => (vk::BlendOp::MAX, one, one),
    };
    let (color, alpha) = (op(b.color), op(b.alpha));
    vk::PipelineColorBlendAttachmentState {
        blend_enable: vk::TRUE,
        src_color_blend_factor: color.1,
        dst_color_blend_factor: color.2,
        color_blend_op: color.0,
        src_alpha_blend_factor: alpha.1,
        dst_alpha_blend_factor: alpha.2,
        alpha_blend_op: alpha.0,
        color_write_mask: all,
    }
}

pub fn graphics(gpu: &Arc<Gpu>, root: vk::PipelineLayout, d: &PipelineDesc) -> Result<Program> {
    let place = |e: Error| e.at(d.name);
    let vertex = Module::new(gpu, &d.vertex).map_err(place)?;
    let fragment = d.fragment.map(|f| Module::new(gpu, &f)).transpose();
    let fragment = fragment.map_err(place)?;
    let mut shaders = vec![vertex.stage(vk::ShaderStageFlags::VERTEX)];
    if let Some(f) = &fragment {
        shaders.push(f.stage(vk::ShaderStageFlags::FRAGMENT))
    }
    let bindings: Vec<_> = (0..)
        .zip(d.streams)
        .map(|(binding, s)| vk::VertexInputBindingDescription {
            binding,
            stride: s.stride,
            input_rate: match s.rate {
                Rate::Vertex => vk::VertexInputRate::VERTEX,
                Rate::Instance => vk::VertexInputRate::INSTANCE,
            },
        })
        .collect();
    let attributes: Vec<_> = (0..)
        .zip(d.streams)
        .flat_map(|(binding, s)| {
            s.attributes
                .iter()
                .map(move |a| vk::VertexInputAttributeDescription {
                    location: a.location,
                    binding,
                    format: attribute(a.format),
                    offset: a.offset,
                })
        })
        .collect();
    let input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&bindings)
        .vertex_attribute_descriptions(&attributes);
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(match d.topology {
        Topology::Triangles => vk::PrimitiveTopology::TRIANGLE_LIST,
        Topology::TriangleStrip => vk::PrimitiveTopology::TRIANGLE_STRIP,
    });
    let area = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let bias = d.depth.map_or((0, 0.), |d| d.bias);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(match d.cull {
            Cull::None => vk::CullModeFlags::NONE,
            Cull::Front => vk::CullModeFlags::FRONT,
            Cull::Back => vk::CullModeFlags::BACK,
        })
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .depth_bias_enable(bias != (0, 0.))
        .depth_bias_constant_factor(bias.0 as f32)
        .depth_bias_slope_factor(bias.1)
        .line_width(1.);
    let samples = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::from_raw(d.outputs.samples));
    let depth = d.depth.map_or_else(Default::default, |s| {
        vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(s.write)
            .depth_compare_op(compare(s.compare))
    });
    let blends: Vec<_> = d.blends.iter().map(|b| blend(*b)).collect();
    let colors = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blends);
    let moving = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let moving = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&moving);
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&shaders)
        .vertex_input_state(&input)
        .input_assembly_state(&assembly)
        .viewport_state(&area)
        .rasterization_state(&raster)
        .multisample_state(&samples)
        .depth_stencil_state(&depth)
        .color_blend_state(&colors)
        .dynamic_state(&moving)
        .layout(root)
        .render_pass(gpu.pass(&Key::of(d.outputs))?);
    let none = vk::PipelineCache::null();
    // SAFETY: Every structure and both modules outlive the call.
    let made = unsafe { gpu.device.create_graphics_pipelines(none, &[info], None) };
    Program::new(gpu, d.name, made.map(|p| p[0]).map_err(|e| e.1))
}

pub fn compute(
    gpu: &Arc<Gpu>,
    root: vk::PipelineLayout,
    d: &ComputePipelineDesc,
) -> Result<Program> {
    let module = Module::new(gpu, &d.shader).map_err(|e| e.at(d.name))?;
    let info = vk::ComputePipelineCreateInfo::default()
        .stage(module.stage(vk::ShaderStageFlags::COMPUTE))
        .layout(root);
    let none = vk::PipelineCache::null();
    // SAFETY: Every structure and the module outlive the call.
    let made = unsafe { gpu.device.create_compute_pipelines(none, &[info], None) };
    Program::new(gpu, d.name, made.map(|p| p[0]).map_err(|e| e.1))
}
