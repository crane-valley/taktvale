use ash::{ext, khr, vk};
use std::{ffi::CStr, path::Path};
use taktvale_conformance::{Draws, Foreign, Things};
use taktvale_gpu::{Access, Beyond, Commands, CommandsOf, Device, Error, Result};
use taktvale_shaders::{Compiler, Form};
use taktvale_vulkan::{Config, Feature, Recording, Vulkan, layout};

const FILE: &str = "../../tools/conformance/hlsl/outside.hlsl";
const MAIN: &CStr = c"main";

pub fn with_meshes(config: Config) -> Config {
    Config {
        extensions: vec![
            ext::mesh_shader::NAME,
            khr::spirv_1_4::NAME,
            khr::shader_float_controls::NAME,
        ],
        features: vec![Feature::of(
            "meshShader",
            |f: &mut vk::PhysicalDeviceMeshShaderFeaturesEXT| &mut f.mesh_shader,
        )],
        ..config
    }
}

pub struct Own {
    device: ash::Device,
    calls: ext::mesh_shader::Device,
    set_layout: vk::DescriptorSetLayout,
    roots: [vk::PipelineLayout; 2],
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    view: vk::ImageView,
    fill: vk::Pipeline,
    mesh: Option<vk::Pipeline>,
}
impl Drop for Own {
    fn drop(&mut self) {
        let d = &self.device;
        // SAFETY: The case has waited for the only submission that used them.
        unsafe {
            for p in self.mesh.into_iter().chain([self.fill]) {
                d.destroy_pipeline(p, None)
            }
            for r in self.roots {
                d.destroy_pipeline_layout(r, None)
            }
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
            d.destroy_image_view(self.view, None)
        }
    }
}

fn fault(e: vk::Result) -> Error {
    Error::invalid(e.to_string())
}
const WHOLE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

fn module(d: &ash::Device, code: &[u8]) -> Result<vk::ShaderModule> {
    let words: Vec<u32> = code
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w))
        .collect();
    let info = vk::ShaderModuleCreateInfo::default().code(&words);
    // SAFETY: The code outlives the call.
    unsafe { d.create_shader_module(&info, None) }.map_err(fault)
}
fn stage(
    module: vk::ShaderModule,
    stage: vk::ShaderStageFlags,
) -> vk::PipelineShaderStageCreateInfo<'static> {
    let info = vk::PipelineShaderStageCreateInfo::default();
    info.stage(stage).module(module).name(MAIN)
}

fn mesh_pipeline(
    d: &ash::Device,
    root: vk::PipelineLayout,
    pass: vk::RenderPass,
    code: [&[u8]; 2],
) -> Result<vk::Pipeline> {
    let modules = [module(d, code[0])?, module(d, code[1])?];
    let stages = [
        stage(modules[0], vk::ShaderStageFlags::MESH_EXT),
        stage(modules[1], vk::ShaderStageFlags::FRAGMENT),
    ];
    let view = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.);
    let samples = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let one = [vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&one);
    let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .viewport_state(&view)
        .rasterization_state(&raster)
        .multisample_state(&samples)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(root)
        .render_pass(pass);
    // SAFETY: Every structure outlives the call.
    unsafe {
        let made = d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
        for m in modules {
            d.destroy_shader_module(m, None)
        }
        Ok(made.map_err(|e| fault(e.1))?[0])
    }
}

fn make(vulkan: &Vulkan, things: &Things, [fill, meshes, green]: [&[u8]; 3]) -> Result<Own> {
    let d = vulkan.device().clone();
    let (words, picture) = (vulkan.buffer(things.words)?, vulkan.image(things.picture)?);
    let slot = |binding, kind| {
        vk::DescriptorSetLayoutBinding::default()
            .binding(binding)
            .descriptor_type(kind)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
    };
    let kinds = [
        vk::DescriptorType::STORAGE_BUFFER,
        vk::DescriptorType::STORAGE_IMAGE,
    ];
    let slots = [slot(0, kinds[0]), slot(1, kinds[1])];
    let sizes = kinds.map(|ty| vk::DescriptorPoolSize {
        ty,
        descriptor_count: 1,
    });
    let module = module(&d, fill)?;
    // SAFETY: Every structure outlives its call, and `Own` destroys what was
    // made.
    unsafe {
        let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&slots);
        let set_layout = d.create_descriptor_set_layout(&info, None).map_err(fault)?;
        let layouts = [set_layout];
        let root = |layouts: &[vk::DescriptorSetLayout]| {
            let info = vk::PipelineLayoutCreateInfo::default().set_layouts(layouts);
            d.create_pipeline_layout(&info, None).map_err(fault)
        };
        let roots = [root(&layouts)?, root(&[])?];
        let info = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&sizes);
        let pool = d.create_descriptor_pool(&info, None).map_err(fault)?;
        let info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        let set = d.allocate_descriptor_sets(&info).map_err(fault)?[0];
        let info = vk::ImageViewCreateInfo::default()
            .image(picture.image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(picture.format)
            .subresource_range(WHOLE);
        let view = d.create_image_view(&info, None).map_err(fault)?;
        let buffers = [vk::DescriptorBufferInfo {
            buffer: words.buffer,
            offset: words.offset,
            range: words.size,
        }];
        let images = [vk::DescriptorImageInfo {
            sampler: vk::Sampler::null(),
            image_view: view,
            image_layout: layout(Access::EXTERNAL, false),
        }];
        let write = |binding, kind| {
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(binding)
                .descriptor_type(kind)
        };
        let writes = [
            write(0, kinds[0]).buffer_info(&buffers),
            write(1, kinds[1]).image_info(&images),
        ];
        d.update_descriptor_sets(&writes, &[]);
        let info = vk::ComputePipelineCreateInfo::default()
            .stage(stage(module, vk::ShaderStageFlags::COMPUTE))
            .layout(roots[0]);
        let made = d.create_compute_pipelines(vk::PipelineCache::null(), &[info], None);
        d.destroy_shader_module(module, None);
        let pass = vulkan.render_pass(&things.outputs)?;
        let can = vulkan.support().beyond.contains(Beyond::MESH_SHADING);
        let mesh = can.then(|| mesh_pipeline(&d, roots[1], pass, [meshes, green]));
        Ok(Own {
            calls: ext::mesh_shader::Device::new(vulkan.instance(), &d),
            set_layout,
            roots,
            pool,
            set,
            view,
            fill: made.map_err(|e| fault(e.1))?[0],
            mesh: mesh.transpose()?,
            device: d,
        })
    }
}

impl Foreign<Vulkan> for Own {
    fn new(d: &Vulkan, things: &Things) -> Result<Self> {
        let dxc =
            std::env::var_os("TAKTVALE_SHADERS_DXC").expect("TAKTVALE_SHADERS_DXC names dxc.exe");
        let compiler = Compiler::beside(Path::new(&dxc)).map_err(Error::invalid)?;
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
        let code = |entry, target, environment| {
            let made = compiler.plain(&file, entry, target, Form::Spirv, environment);
            made.map_err(Error::invalid)
        };
        let shaders = [
            code("fill", "cs_6_0", "vulkan1.1")?,
            code("mesh", "ms_6_5", "vulkan1.1spirv1.4")?,
            code("green", "ps_6_0", "vulkan1.1")?,
        ];
        make(d, things, shaders.each_ref().map(|s| &s[..]))
    }
    fn meshes(&self) -> bool {
        self.mesh.is_some()
    }
    fn fill<'a: 'r, 'r>(&self, c: &mut CommandsOf<'a, 'r, Vulkan>, _: bool)
    where
        Recording<'a>: 'r,
    {
        let compute = vk::PipelineBindPoint::COMPUTE;
        c.native("fill", Some(3), |vulkan, list| {
            let d = vulkan.device();
            // SAFETY: What is bound outlives the submission, which the case
            // waits for.
            unsafe {
                d.cmd_bind_pipeline(list, compute, self.fill);
                d.cmd_bind_descriptor_sets(list, compute, self.roots[0], 0, &[self.set], &[]);
                d.cmd_dispatch(list, 8, 8, 1)
            }
            Ok(())
        })
    }
    fn draw<'a: 'r, 'r>(
        &self,
        r: &mut <CommandsOf<'a, 'r, Vulkan> as Commands>::Raster,
        draws: Draws,
    ) where
        Recording<'a>: 'r,
    {
        r.native(|vulkan, list| {
            let d = vulkan.device();
            let extent = |width| vk::Extent2D { width, height: 64 };
            let view = vk::Viewport {
                width: 64.,
                height: 64.,
                max_depth: 1.,
                ..Default::default()
            };
            // SAFETY: As above. The structures are copied by the list.
            unsafe {
                d.cmd_set_viewport(list, 0, &[view]);
                d.cmd_set_scissor(list, 0, &[extent(16).into()]);
                if let (Draws::Mesh, Some(mesh)) = (draws, self.mesh) {
                    d.cmd_bind_pipeline(list, vk::PipelineBindPoint::GRAPHICS, mesh);
                    self.calls.cmd_draw_mesh_tasks(list, 1, 1, 1)
                }
            }
            Ok(())
        })
    }
}
