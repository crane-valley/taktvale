use super::format::formats;
use std::ffi::c_void;
use taktvale_gpu::{Caps, Error, Format, FormatTable, FormatUse, Limits, Result, Support};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::DXGI_FORMAT};

pub const STREAMS: usize = D3D12_IA_VERTEX_INPUT_RESOURCE_SLOT_COUNT as usize;

#[derive(Clone, Copy, Debug)]
pub struct Tiers {
    pub enhanced_barriers: bool,
    pub mixed_heaps: bool,
    pub render_passes: i32,
}

fn ask<T>(device: &ID3D12Device, feature: D3D12_FEATURE, mut data: T) -> Result<T> {
    // SAFETY: The structure is the one of this feature and is written in place.
    unsafe {
        let at = (&raw mut data).cast::<c_void>();
        device.CheckFeatureSupport(feature, at, size_of::<T>() as u32)
    }
    .map_err(|e| super::fault("feature support", e))?;
    Ok(data)
}

pub fn tiers(device: &ID3D12Device) -> Result<Tiers> {
    let options = ask(
        device,
        D3D12_FEATURE_D3D12_OPTIONS,
        D3D12_FEATURE_DATA_D3D12_OPTIONS::default(),
    )?;
    let options5 = ask(
        device,
        D3D12_FEATURE_D3D12_OPTIONS5,
        D3D12_FEATURE_DATA_D3D12_OPTIONS5::default(),
    );
    let options12 = ask(
        device,
        D3D12_FEATURE_D3D12_OPTIONS12,
        D3D12_FEATURE_DATA_D3D12_OPTIONS12::default(),
    );
    Ok(Tiers {
        enhanced_barriers: options12.is_ok_and(|o| o.EnhancedBarriersSupported.as_bool()),
        mixed_heaps: options.ResourceHeapTier == D3D12_RESOURCE_HEAP_TIER_2,
        render_passes: options5.map_or(0, |o| o.RenderPassesTier.0),
    })
}

fn uses(device: &ID3D12Device, format: DXGI_FORMAT) -> i32 {
    let data = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    ask(device, D3D12_FEATURE_FORMAT_SUPPORT, data).map_or(0, |d| d.Support1.0)
}

pub fn support(device: &ID3D12Device, memory: u64) -> Result<Support> {
    let mut table = FormatTable::empty();
    for &format in Format::ALL {
        let Some(f) = formats(format) else { continue };
        let (read, drawn) = (uses(device, f.sampled), uses(device, f.target));
        let depth = format.is_depth();
        for (bits, bit, uses) in [
            (read, D3D12_FORMAT_SUPPORT1_SHADER_LOAD, FormatUse::SAMPLED),
            (read, D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE, FormatUse::LINEAR),
            (drawn, D3D12_FORMAT_SUPPORT1_RENDER_TARGET, FormatUse::COLOR),
            (drawn, D3D12_FORMAT_SUPPORT1_BLENDABLE, FormatUse::BLEND),
            (drawn, D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL, FormatUse::DEPTH),
            (
                drawn,
                D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET,
                FormatUse::MULTISAMPLE,
            ),
            (
                drawn,
                D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE,
                FormatUse::RESOLVE,
            ),
        ] {
            let filtered = depth && uses == FormatUse::LINEAR;
            if bits & bit.0 != 0 && !filtered {
                table = table.set(&[format], uses)
            }
        }
    }
    let mut sample_counts = 1;
    for count in [2, 4, 8] {
        let data = D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS {
            Format: formats(Format::Rgba16Float).unwrap().target,
            SampleCount: count,
            ..Default::default()
        };
        let levels = ask(device, D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS, data);
        if levels.is_ok_and(|l| l.NumQualityLevels > 0) {
            sample_counts += count
        }
    }
    let model = D3D12_FEATURE_DATA_SHADER_MODEL {
        HighestShaderModel: D3D_SHADER_MODEL_6_0,
    };
    let model = ask(device, D3D12_FEATURE_SHADER_MODEL, model)?.HighestShaderModel;
    if model.0 < D3D_SHADER_MODEL_6_0.0 {
        return Err(Error::unsupported("shader model 6.0"));
    }
    let support = Support {
        limits: Limits {
            texture_side: D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION,
            texture_depth: D3D12_REQ_TEXTURE3D_U_V_OR_W_DIMENSION,
            texture_layers: D3D12_REQ_TEXTURE2D_ARRAY_AXIS_DIMENSION,
            sample_counts,
            groups: 4,
            constant_range: 65536,
            storage_range: (memory / 4).clamp(128 << 20, (2 << 30) - 1),
            inline_bytes: 240,
            constant_align: D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT,
            storage_align: 16,
            copy_offset_align: D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT,
            copy_row_align: D3D12_TEXTURE_DATA_PITCH_ALIGNMENT,
            stage_samplers: 16,
            stage_constants: 14,
            stage_storage: 64,
            stage_sampled: 128,
            stage_pixel_inputs: 8,
            stage_resources: 200,
            color_attachments: 8,
            fragment_outputs: 64,
            color_bytes: 128,
            vertex_buffers: STREAMS as u32,
            vertex_attributes: 32,
            vertex_stride: 2048,
            vertex_offset: 2047,
            compute_group_size: [1024; 3],
            compute_threads: 1024,
            compute_groups: 65535,
            upload_bytes: 256 << 20,
        },
        caps: Caps {
            anisotropy: 16,
            timing: true,
            tile_memory: false,
            sampled_depth_attachment: true,
            indirect_first_instance: true,
        },
        formats: table,
    };
    support.check()?;
    Ok(support)
}
