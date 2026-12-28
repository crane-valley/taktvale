use crate::{format::format, gpu::fault};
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

pub fn known(
    instance: &ash::Instance,
    device: vk::PhysicalDevice,
    queue: &vk::QueueFamilyProperties,
    within: Option<&Support>,
) -> Result<Known> {
    // SAFETY: The physical device belongs to the instance.
    let found = unsafe { instance.enumerate_device_extension_properties(device) }
        .map_err(|e| fault("extensions", e))?;
    let extensions = [khr::load_store_op_none::NAME, ext::load_store_op_none::NAME];
    let store_none = extensions.into_iter().find(|name| {
        found
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(*name))
    });
    let mut draws = vk::PhysicalDeviceShaderDrawParametersFeatures::default();
    let mut pointers = vk::PhysicalDeviceVariablePointersFeatures::default();
    let mut features = vk::PhysicalDeviceFeatures2::default()
        .push_next(&mut draws)
        .push_next(&mut pointers);
    // SAFETY: The device belongs to the instance and has Vulkan 1.1. The calls
    // fill structures that outlive them.
    let (properties, memory) = unsafe {
        instance.get_physical_device_features2(device, &mut features);
        (
            instance.get_physical_device_properties(device),
            instance.get_physical_device_memory_properties(device),
        )
    };
    let features = features.features;
    if draws.shader_draw_parameters & pointers.variable_pointers == 0 {
        return Err(Error::unsupported(
            "shader draw parameters, variable pointers",
        ));
    }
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
        },
        formats: formats(instance, device)?,
    };
    if let Some(limit) = within {
        support = support.both(limit)
    }
    support.check()?;
    on.sampler_anisotropy = (support.caps.anisotropy > 1).into();
    on.draw_indirect_first_instance = support.caps.indirect_first_instance.into();
    on.multi_draw_indirect = features.multi_draw_indirect & u32::from(within.is_none());
    let name = properties.device_name_as_c_str().unwrap_or_default();
    Ok(Known {
        name: name.to_string_lossy().into_owned(),
        store_none: store_none.filter(|_| support.caps.sampled_depth_attachment),
        kind: properties.device_type,
        version: properties.api_version,
        support,
        features: on,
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

fn formats(instance: &ash::Instance, device: vk::PhysicalDevice) -> Result<FormatTable> {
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
