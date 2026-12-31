use super::{Runtime, format::formats};
use std::ffi::c_void;
use taktvale_gpu::{
    Beyond, Caps, Error, Format, FormatTable, FormatUse, Limits, Result, ShaderFeatures, Support,
};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::DXGI_FORMAT};

pub const STREAMS: usize = D3D12_IA_VERTEX_INPUT_RESOURCE_SLOT_COUNT as usize;

#[derive(Clone, Copy, Debug)]
pub struct Tiers {
    pub enhanced_barriers: bool,
    pub render_passes: bool,
    pub pass_tier: i32,
    pub mixed_heaps: bool,
}
impl Tiers {
    pub fn within(self, runtime: Runtime) -> Self {
        use Runtime::*;
        Self {
            enhanced_barriers: self.enhanced_barriers && matches!(runtime, Newest | Passless),
            render_passes: self.render_passes && matches!(runtime, Newest | States),
            mixed_heaps: self.mixed_heaps && runtime != Oldest,
            ..self
        }
    }
}

pub fn ask<T>(device: &ID3D12Device, feature: D3D12_FEATURE, mut data: T) -> Result<T> {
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
    let options18 = ask(
        device,
        D3D12_FEATURE_D3D12_OPTIONS18,
        D3D12_FEATURE_DATA_D3D12_OPTIONS18::default(),
    );
    Ok(Tiers {
        enhanced_barriers: options12.is_ok_and(|o| o.EnhancedBarriersSupported.as_bool()),
        render_passes: options18.is_ok_and(|o| o.RenderPassesValid.as_bool()),
        pass_tier: options5.map_or(0, |o| o.RenderPassesTier.0),
        mixed_heaps: options.ResourceHeapTier == D3D12_RESOURCE_HEAP_TIER_2,
    })
}

fn uses(device: &ID3D12Device, format: DXGI_FORMAT) -> (i32, i32) {
    let data = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    ask(device, D3D12_FEATURE_FORMAT_SUPPORT, data).map_or((0, 0), |d| (d.Support1.0, d.Support2.0))
}

// A runtime refuses the question for a model that is newer than itself.
pub(crate) fn shader_model(device: &ID3D12Device) -> i32 {
    let known = [
        D3D_SHADER_MODEL_6_5,
        D3D_SHADER_MODEL_6_4,
        D3D_SHADER_MODEL_6_3,
        D3D_SHADER_MODEL_6_2,
        D3D_SHADER_MODEL_6_1,
        D3D_SHADER_MODEL_6_0,
    ];
    let answer = known.into_iter().find_map(|model| {
        let data = D3D12_FEATURE_DATA_SHADER_MODEL {
            HighestShaderModel: model,
        };
        ask(device, D3D12_FEATURE_SHADER_MODEL, data).ok()
    });
    answer.map_or(0, |a| a.HighestShaderModel.0)
}

fn shaders(device: &ID3D12Device, model: i32) -> (ShaderFeatures, [u32; 2]) {
    let one = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
    let one = ask(device, D3D12_FEATURE_D3D12_OPTIONS1, one).unwrap_or_default();
    let four = D3D12_FEATURE_DATA_D3D12_OPTIONS4::default();
    let four = ask(device, D3D12_FEATURE_D3D12_OPTIONS4, four).unwrap_or_default();
    let (mut out, mut size) = (ShaderFeatures::NONE, [0; 2]);
    if one.WaveOps.as_bool() {
        out |= ShaderFeatures::SUBGROUPS;
        size = [
            one.WaveLaneCountMin,
            one.WaveLaneCountMax.max(one.WaveLaneCountMin),
        ]
    }
    if four.Native16BitShaderOpsSupported.as_bool() && model >= D3D_SHADER_MODEL_6_2.0 {
        out |= ShaderFeatures::SHORT
    }
    if one.Int64ShaderOps.as_bool() {
        out |= ShaderFeatures::LONG
    }
    (out, size)
}

fn beyond(device: &ID3D12Device, model: i32) -> Beyond {
    let zero = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    let zero = ask(device, D3D12_FEATURE_D3D12_OPTIONS, zero).unwrap_or_default();
    let five = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
    let five = ask(device, D3D12_FEATURE_D3D12_OPTIONS5, five).unwrap_or_default();
    let six = D3D12_FEATURE_DATA_D3D12_OPTIONS6::default();
    let six = ask(device, D3D12_FEATURE_D3D12_OPTIONS6, six).unwrap_or_default();
    let seven = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
    let seven = ask(device, D3D12_FEATURE_D3D12_OPTIONS7, seven).unwrap_or_default();
    let (rays, rate) = (five.RaytracingTier.0, six.VariableShadingRateTier.0);
    let all = [
        (
            Beyond::MESH_SHADING,
            seven.MeshShaderTier.0 >= D3D12_MESH_SHADER_TIER_1.0,
            D3D_SHADER_MODEL_6_5,
        ),
        (
            Beyond::RAY_QUERY,
            rays >= D3D12_RAYTRACING_TIER_1_1.0,
            D3D_SHADER_MODEL_6_5,
        ),
        (
            Beyond::RAY_PIPELINES,
            rays >= D3D12_RAYTRACING_TIER_1_0.0,
            D3D_SHADER_MODEL_6_3,
        ),
        (
            Beyond::SHADING_RATE_DRAW,
            rate >= D3D12_VARIABLE_SHADING_RATE_TIER_1.0,
            D3D_SHADER_MODEL_6_0,
        ),
        (
            Beyond::SHADING_RATE_IMAGE,
            rate >= D3D12_VARIABLE_SHADING_RATE_TIER_2.0,
            D3D_SHADER_MODEL_6_0,
        ),
        (
            Beyond::UNBOUNDED_TEXTURES,
            zero.ResourceBindingTier.0 >= D3D12_RESOURCE_BINDING_TIER_2.0,
            D3D_SHADER_MODEL_6_0,
        ),
    ];
    let there = all.into_iter().filter(|a| a.1 && model >= a.2.0);
    there.fold(Beyond::NONE, |b, a| b | a.0)
}

pub fn support(device: &ID3D12Device, memory: u64) -> Result<Support> {
    let mut table = FormatTable::empty();
    for &format in Format::ALL {
        let Some(f) = formats(format) else { continue };
        let ((read, _), (drawn, typed)) = (uses(device, f.sampled), uses(device, f.target));
        let depth = format.is_depth();
        let views = drawn & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0;
        if views && format.is_storable() && typed & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0 {
            table = table.set(&[format], FormatUse::STORAGE);
            if typed & D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD.0 != 0 {
                table = table.set(&[format], FormatUse::STORAGE_READ)
            }
        }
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
    let model = shader_model(device);
    if model < D3D_SHADER_MODEL_6_0.0 {
        return Err(Error::unsupported("shader model 6.0"));
    }
    let (shaders, subgroup_size) = shaders(device, model);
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
            stage_storage_textures: 64,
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
            shaders,
            subgroup_size,
        },
        beyond: beyond(device, model),
        formats: table,
    };
    support.check()?;
    Ok(support)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_runtime_uses_less_of_what_the_device_has() {
        let uses = |has: bool, runtime| {
            let device = Tiers {
                enhanced_barriers: has,
                render_passes: has,
                pass_tier: 0,
                mixed_heaps: has,
            };
            let t = device.within(runtime);
            [t.enhanced_barriers, t.render_passes, t.mixed_heaps]
        };
        assert_eq!(uses(true, Runtime::Newest), [true; 3]);
        assert_eq!(uses(true, Runtime::States), [false, true, true]);
        assert_eq!(uses(true, Runtime::Passless), [true, false, true]);
        assert_eq!(uses(true, Runtime::Oldest), [false; 3]);
        assert_eq!(uses(false, Runtime::Newest), [false; 3])
    }
}
