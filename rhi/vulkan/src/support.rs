use crate::{
    feature::{Feature, ask, switch_on},
    format::{format, plain_storage},
    gpu::fault,
    open::Config,
};
use ash::{ext, khr, vk};
use std::ffi::CStr;
use taktvale_gpu::*;

pub const STREAMS: usize = 16;

pub struct Known {
    pub name: String,
    pub kind: vk::PhysicalDeviceType,
    pub version: u32,
    pub support: Support,
    pub features: vk::PhysicalDeviceFeatures,
    pub enabled: Vec<Feature>,
    pub extensions: Vec<&'static CStr>,
    pub memory: vk::PhysicalDeviceMemoryProperties,
    pub lazy: u32,
    pub clock: (f64, u64),
    /// The extension through which a pass leaves alone what it only reads.
    pub store_none: Option<&'static CStr>,
}

impl Known {
    pub fn rank(&self) -> (u8, u64) {
        let kind = match self.kind {
            vk::PhysicalDeviceType::DISCRETE_GPU => 4,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 3,
            vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
            vk::PhysicalDeviceType::CPU => 1,
            _ => 0,
        };
        let own = |h: &&vk::MemoryHeap| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL);
        let heaps = self.memory.memory_heaps_as_slice().iter();
        (kind, heaps.filter(own).map(|h| h.size).sum())
    }
}

fn needed(all: &vk::PhysicalDeviceFeatures) -> Result<vk::PhysicalDeviceFeatures> {
    let mut on = vk::PhysicalDeviceFeatures::default();
    let mut missing = vec![];
    macro_rules! need {
        ($($name:ident)*) => {$(
            on.$name = all.$name;
            if all.$name == 0 {
                missing.push(stringify!($name))
            }
        )*};
    }
    need!(independent_blend image_cube_array full_draw_index_uint32 sample_rate_shading shader_int16
        shader_uniform_buffer_array_dynamic_indexing shader_sampled_image_array_dynamic_indexing
        shader_storage_buffer_array_dynamic_indexing);
    if missing.is_empty() {
        Ok(on)
    } else {
        Err(Error::unsupported(missing.join(", ")))
    }
}

macro_rules! feature {
    ($structure:ident $bit:ident) => {
        Feature::of(stringify!($bit), |f: &mut vk::$structure| &mut f.$bit)
    };
}

fn beyond() -> [(Beyond, &'static CStr, Feature); 7] {
    let rates = khr::fragment_shading_rate::NAME;
    let arrays = ext::descriptor_indexing::NAME;
    let many = Beyond::UNBOUNDED_TEXTURES;
    [
        (
            Beyond::MESH_SHADING,
            ext::mesh_shader::NAME,
            feature!(PhysicalDeviceMeshShaderFeaturesEXT mesh_shader),
        ),
        (
            Beyond::RAY_QUERY,
            khr::ray_query::NAME,
            feature!(PhysicalDeviceRayQueryFeaturesKHR ray_query),
        ),
        (
            Beyond::RAY_PIPELINES,
            khr::ray_tracing_pipeline::NAME,
            feature!(PhysicalDeviceRayTracingPipelineFeaturesKHR ray_tracing_pipeline),
        ),
        (
            Beyond::SHADING_RATE_DRAW,
            rates,
            feature!(PhysicalDeviceFragmentShadingRateFeaturesKHR pipeline_fragment_shading_rate),
        ),
        (
            Beyond::SHADING_RATE_IMAGE,
            rates,
            feature!(PhysicalDeviceFragmentShadingRateFeaturesKHR attachment_fragment_shading_rate),
        ),
        (
            many,
            arrays,
            feature!(PhysicalDeviceDescriptorIndexingFeatures runtime_descriptor_array),
        ),
        (
            many,
            arrays,
            feature!(PhysicalDeviceDescriptorIndexingFeatures descriptor_binding_partially_bound),
        ),
    ]
}

/// The size, if the compute stage has every operation that the contract names.
fn subgroups(instance: &ash::Instance, device: vk::PhysicalDevice) -> Option<u32> {
    use vk::SubgroupFeatureFlags as Flag;
    let mut own = vk::PhysicalDeviceSubgroupProperties::default();
    let mut all = vk::PhysicalDeviceProperties2::default().push_next(&mut own);
    // SAFETY: The device belongs to the instance and has Vulkan 1.1. The call
    // fills structures that outlive it.
    unsafe { instance.get_physical_device_properties2(device, &mut all) }
    let needed = Flag::BASIC | Flag::VOTE | Flag::ARITHMETIC | Flag::BALLOT;
    let there = own.supported_stages.contains(vk::ShaderStageFlags::COMPUTE)
        && own.supported_operations.contains(needed);
    there.then_some(own.subgroup_size)
}

pub fn known(
    instance: &ash::Instance,
    device: vk::PhysicalDevice,
    queue: &vk::QueueFamilyProperties,
    config: &Config,
) -> Result<Known> {
    let within = config.within.as_ref();
    // SAFETY: The device belongs to the instance and has Vulkan 1.1.
    let (properties, memory, found) = unsafe {
        (
            instance.get_physical_device_properties(device),
            instance.get_physical_device_memory_properties(device),
            instance.enumerate_device_extension_properties(device),
        )
    };
    let found = found.map_err(|e| fault("extensions", e))?;
    let has = |name: &CStr| {
        found
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(name))
    };
    let kept = [khr::load_store_op_none::NAME, ext::load_store_op_none::NAME];
    let store_none = kept.into_iter().find(|name| has(name));
    if let Some(f) = config.features.iter().find(|f| f.is_of_a_version()) {
        let why = format!("{} is asked for with a version, not an extension", f.name);
        return Err(Error::invalid(why));
    }
    let lacking = config.extensions.iter().filter(|e| !has(e));
    let mut missing: Vec<String> = lacking.map(|e| e.to_string_lossy().into()).collect();
    if !missing.is_empty() {
        return Err(Error::unsupported(missing.join(", ")));
    }
    let mut enabled = vec![
        feature!(PhysicalDeviceShaderDrawParametersFeatures shader_draw_parameters),
        feature!(PhysicalDeviceVariablePointersFeatures variable_pointers),
        feature!(PhysicalDeviceVariablePointersFeatures variable_pointers_storage_buffer),
    ];
    enabled.extend(&config.features);
    let mut extensions = config.extensions.clone();
    let halves = khr::shader_float16_int8::NAME;
    let short = [
        feature!(PhysicalDeviceShaderFloat16Int8Features shader_float16),
        feature!(PhysicalDevice16BitStorageFeatures storage_buffer16_bit_access),
    ];
    let (beyond, mut all) = (beyond(), enabled.clone());
    if has(halves) {
        all.extend(short)
    }
    all.extend(beyond.iter().filter(|b| has(b.1)).map(|b| b.2));
    let answer = ask(instance, device, &all);
    let features = answer.core;
    let lacking = enabled.iter().filter(|f| !answer.has(f));
    missing.extend(lacking.map(|f| f.name.to_owned()));
    if !missing.is_empty() {
        return Err(Error::unsupported(missing.join(", ")));
    }
    let mut shaders = ShaderFeatures::NONE;
    let subgroup = subgroups(instance, device);
    if subgroup.is_some() {
        shaders |= ShaderFeatures::SUBGROUPS
    }
    if has(halves) && short.iter().all(|f| answer.has(f)) {
        shaders |= ShaderFeatures::SHORT
    }
    if features.shader_int64 != 0 {
        shaders |= ShaderFeatures::LONG
    }
    let lacking = beyond
        .iter()
        .filter(|(_, extension, feature)| !has(extension) || !answer.has(feature));
    let lacking = lacking.fold(Beyond::NONE, |all, b| all | b.0);
    let beyond = beyond.iter().fold(Beyond::NONE, |all, b| all | b.0);
    let mut on = needed(&features)?;
    let lazy = (0..)
        .zip(memory.memory_types_as_slice())
        .filter(|(_, t)| {
            let flags = t.property_flags;
            flags.contains(vk::MemoryPropertyFlags::LAZILY_ALLOCATED)
        })
        .fold(0, |all, (i, _): (u32, _)| all | 1 << i);
    let l = &properties.limits;
    let bits = queue.timestamp_valid_bits;
    let mut support = Support {
        limits: limits(l, lazy != 0),
        caps: Caps {
            anisotropy: if features.sampler_anisotropy != 0 {
                (l.max_sampler_anisotropy as u8).clamp(1, 16)
            } else {
                1
            },
            timing: bits > 0 && l.timestamp_period > 0.,
            tile_memory: lazy != 0,
            sampled_depth_attachment: store_none.is_some(),
            indirect_first_instance: features.draw_indirect_first_instance != 0,
            shaders,
            subgroup_size: [subgroup.unwrap_or(0); 2],
        },
        beyond: beyond.without(lacking),
        formats: formats(
            instance,
            device,
            features.shader_storage_image_extended_formats != 0,
        )?,
    };
    if let Some(limit) = within {
        support = support.both(limit)
    }
    support.check()?;
    on.sampler_anisotropy = (support.caps.anisotropy > 1).into();
    on.shader_storage_image_extended_formats = features.shader_storage_image_extended_formats;
    on.draw_indirect_first_instance = support.caps.indirect_first_instance.into();
    on.multi_draw_indirect = features.multi_draw_indirect & u32::from(within.is_none());
    if support.caps.shaders.contains(ShaderFeatures::SHORT) {
        enabled.extend(short);
        extensions.push(halves)
    }
    if support.caps.shaders.contains(ShaderFeatures::LONG) {
        on.shader_int64 = vk::TRUE
    }
    for f in &config.features {
        switch_on(&mut on, f)
    }
    let name = properties.device_name_as_c_str().unwrap_or_default();
    Ok(Known {
        name: name.to_string_lossy().into_owned(),
        store_none: store_none.filter(|_| support.caps.sampled_depth_attachment),
        kind: properties.device_type,
        version: properties.api_version,
        support,
        features: on,
        enabled,
        extensions,
        memory,
        lazy,
        clock: (
            l.timestamp_period as f64,
            u64::MAX >> (64 - bits.clamp(1, 64)),
        ),
    })
}

fn limits(l: &vk::PhysicalDeviceLimits, tiles: bool) -> Limits {
    // Texels of 16 bytes start at multiples of 16 in a buffer.
    let texel = |best: u64| best.max(16) as u32;
    let samples = l.framebuffer_color_sample_counts & l.framebuffer_depth_sample_counts;
    Limits {
        texture_side: l.max_image_dimension2_d.min(l.max_framebuffer_width),
        texture_depth: l.max_image_dimension3_d,
        texture_layers: l.max_image_array_layers,
        sample_counts: samples.as_raw(),
        groups: l.max_bound_descriptor_sets.min(GROUPS as u32 + 1),
        constant_range: l.max_uniform_buffer_range.min(65536),
        storage_range: l.max_storage_buffer_range as u64,
        inline_bytes: l.max_push_constants_size,
        constant_align: l.min_uniform_buffer_offset_alignment as u32,
        storage_align: l.min_storage_buffer_offset_alignment as u32,
        copy_offset_align: texel(l.optimal_buffer_copy_offset_alignment),
        copy_row_align: texel(l.optimal_buffer_copy_row_pitch_alignment),
        stage_samplers: l.max_per_stage_descriptor_samplers,
        stage_constants: l.max_per_stage_descriptor_uniform_buffers,
        stage_storage: l.max_per_stage_descriptor_storage_buffers,
        stage_storage_textures: l.max_per_stage_descriptor_storage_images,
        stage_sampled: l.max_per_stage_descriptor_sampled_images,
        stage_pixel_inputs: l.max_per_stage_descriptor_input_attachments,
        stage_resources: l.max_per_stage_resources,
        color_attachments: l.max_color_attachments.min(8),
        fragment_outputs: l.max_fragment_combined_output_resources,
        // No limit of Vulkan says how much a tile holds.
        color_bytes: if tiles { 32 } else { 128 },
        vertex_buffers: l.max_vertex_input_bindings.min(STREAMS as u32),
        vertex_attributes: l.max_vertex_input_attributes.min(32),
        vertex_stride: l.max_vertex_input_binding_stride,
        vertex_offset: l.max_vertex_input_attribute_offset,
        compute_group_size: l.max_compute_work_group_size,
        compute_threads: l.max_compute_work_group_invocations,
        compute_groups: l.max_compute_work_group_count[0]
            .min(l.max_compute_work_group_count[1])
            .min(l.max_compute_work_group_count[2]),
        upload_bytes: 256 << 20,
    }
}

fn formats(
    instance: &ash::Instance,
    device: vk::PhysicalDevice,
    extended: bool,
) -> Result<FormatTable> {
    use vk::FormatFeatureFlags as Flag;
    let mut table = FormatTable::empty();
    for &f in Format::ALL {
        // SAFETY: The device belongs to the instance.
        let all = unsafe { instance.get_physical_device_format_properties(device, format(f)) }
            .optimal_tiling_features;
        let has = |flags: Flag| all.contains(flags);
        let mut uses = FormatUse::NONE;
        if has(Flag::SAMPLED_IMAGE | Flag::TRANSFER_DST) {
            uses |= FormatUse::SAMPLED;
            if has(Flag::SAMPLED_IMAGE_FILTER_LINEAR) {
                uses |= FormatUse::LINEAR
            }
        }
        if has(Flag::COLOR_ATTACHMENT) {
            uses |= FormatUse::COLOR;
            if has(Flag::COLOR_ATTACHMENT_BLEND) {
                uses |= FormatUse::BLEND
            }
        }
        if has(Flag::DEPTH_STENCIL_ATTACHMENT) {
            uses |= FormatUse::DEPTH
        }
        if has(Flag::STORAGE_IMAGE) && f.is_storable() && (extended || plain_storage(f)) {
            uses |= FormatUse::STORAGE | FormatUse::STORAGE_READ
        }
        let usage = if uses.contains(FormatUse::COLOR) {
            vk::ImageUsageFlags::COLOR_ATTACHMENT
        } else {
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
        };
        if uses.intersects(FormatUse::COLOR | FormatUse::DEPTH) {
            // SAFETY: As above.
            let image = unsafe {
                instance.get_physical_device_image_format_properties(
                    device,
                    format(f),
                    vk::ImageType::TYPE_2D,
                    vk::ImageTiling::OPTIMAL,
                    usage,
                    vk::ImageCreateFlags::empty(),
                )
            };
            let four = match image {
                Ok(p) => p.sample_counts.contains(vk::SampleCountFlags::TYPE_4),
                Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => false,
                Err(e) => return Err(fault("formats", e)),
            };
            if four {
                uses |= FormatUse::MULTISAMPLE;
                if uses.contains(FormatUse::COLOR) && f.class() == FormatClass::Float {
                    uses |= FormatUse::RESOLVE
                }
            }
        }
        table = table.set(&[f], uses)
    }
    Ok(table)
}
