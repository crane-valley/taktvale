use std::{mem::size_of, ptr};

use serde_json::{Value, json};
use windows::{
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::{
            Direct3D::*,
            Direct3D12::*,
            Dxgi::{Common::*, *},
        },
    },
    core::HRESULT,
};

/// Snapshot node zero for the calling process without opening a second graphics
/// device. A vendor/device pair alone can be ambiguous on a multi-GPU system.
pub fn node_zero_memory(vendor: u32, device: u32, luid: Option<&str>) -> anyhow::Result<Value> {
    let mut match_info = None;
    // SAFETY: DXGI returns owned interfaces. Enumeration ends at NOT_FOUND.
    // The descriptor is read while its adapter is alive.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        for index in 0.. {
            let adapter: IDXGIAdapter4 =
                match factory.EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_UNSPECIFIED) {
                    Ok(a) => a,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(e) => return Err(e.into()),
                };
            let desc = adapter.GetDesc3()?;
            if desc.VendorId != vendor || desc.DeviceId != device {
                continue;
            }
            let id = desc.AdapterLuid;
            let name = format!("{:08x}{:08x}", id.HighPart, id.LowPart);
            if luid.is_some_and(|wanted| name != wanted) {
                continue;
            }
            anyhow::ensure!(match_info.is_none(), "Ambiguous DXGI adapter");
            match_info = Some(json!({
                "luid":name, "node":0, "status":"matched",
                "local":video_memory(&adapter, 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL),
                "non_local":video_memory(&adapter, 0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL),
            }));
        }
    }
    match_info.ok_or_else(|| anyhow::anyhow!("No matching DXGI adapter"))
}

/// Snapshot for the adapter used to create this device.
pub(crate) fn query(device: &ID3D12Device, adapter: &IDXGIAdapter4) -> Value {
    let shader = shader_model(device);
    let binding = check(device, D3D12_FEATURE_DATA_D3D12_OPTIONS::default())
        .map(|options| options.ResourceBindingTier);
    let mesh = check(device, D3D12_FEATURE_DATA_D3D12_OPTIONS7::default());
    let options21 = check(device, D3D12_FEATURE_DATA_D3D12_OPTIONS21::default());

    // SAFETY: The device interface is valid and this call takes no pointers.
    let node_count = unsafe { device.GetNodeCount() };
    let nodes: Vec<_> = (0..node_count)
        .map(|node| {
            let architecture = check(
                device,
                D3D12_FEATURE_DATA_ARCHITECTURE1 {
                    NodeIndex: node,
                    ..Default::default()
                },
            );
            json!({
                "index": node,
                "architecture": report(architecture, true, |architecture| json!({
                    "status": "available",
                    "uma": architecture.UMA.as_bool(),
                    "cache_coherent_uma": architecture.CacheCoherentUMA.as_bool(),
                })),
                "video_memory": {
                    "local": video_memory(adapter, node, DXGI_MEMORY_SEGMENT_GROUP_LOCAL),
                    "non_local": video_memory(adapter, node, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL),
                },
            })
        })
        .collect();

    json!({
        "feature_level": feature_level(device),
        "shader_model": report(shader, true, |(highest, ceiling)| json!({
            "status": support_status(highest != D3D_SHADER_MODEL_NONE),
            "highest": shader_model_version(highest),
            "accepted_query_ceiling": shader_model_version(ceiling),
        })),
        "binding_limits": {
            "shader_model_query_ceiling": shader_model_version(SHADER_MODELS[0]),
            "shader_model_6_10": {"status": "unavailable_in_bindings"},
            "tight_alignment": {"status": "unavailable_in_bindings"},
        },
        "resource_binding": report(binding, false, |tier| json!({
            "status": "available",
            "tier": tier.0,
        })),
        "direct_descriptor_indexing": direct_descriptor_indexing(shader, binding),
        "waves": report(check(device, D3D12_FEATURE_DATA_D3D12_OPTIONS1::default()), true, |waves| json!({
            "status": support_status(waves.WaveOps.as_bool()),
            "lane_count_min": waves.WaveLaneCountMin,
            "lane_count_max": waves.WaveLaneCountMax,
            "total_lane_count": waves.TotalLaneCount,
        })),
        "mesh_shader": report(mesh, true, |feature| tier_status(feature.MeshShaderTier.0)),
        "enhanced_barriers": report(check(device, D3D12_FEATURE_DATA_D3D12_OPTIONS12::default()), true, |feature| {
            json!({"status": support_status(feature.EnhancedBarriersSupported.as_bool())})
        }),
        "gpu_upload_heap": report(check(device, D3D12_FEATURE_DATA_D3D12_OPTIONS16::default()), true, |feature| {
            json!({"status": support_status(feature.GPUUploadHeapSupported.as_bool())})
        }),
        "work_graphs": report(options21, true, |feature| tier_status(feature.WorkGraphsTier.0)),
        "execute_indirect_tier": report(options21, true, |feature| tier_status(feature.ExecuteIndirectTier.0)),
        "formats": formats(device),
        "nodes": nodes,
    })
}

const FEATURE_LEVELS: [D3D_FEATURE_LEVEL; 5] = [
    D3D_FEATURE_LEVEL_12_2,
    D3D_FEATURE_LEVEL_12_1,
    D3D_FEATURE_LEVEL_12_0,
    D3D_FEATURE_LEVEL_11_1,
    D3D_FEATURE_LEVEL_11_0,
];

fn feature_level(device: &ID3D12Device) -> Value {
    let result = check(
        device,
        D3D12_FEATURE_DATA_FEATURE_LEVELS {
            NumFeatureLevels: FEATURE_LEVELS.len() as u32,
            pFeatureLevelsRequested: FEATURE_LEVELS.as_ptr(),
            ..Default::default()
        },
    );
    match result {
        Ok(result) => {
            let name = match result.MaxSupportedFeatureLevel {
                D3D_FEATURE_LEVEL_12_2 => "12_2",
                D3D_FEATURE_LEVEL_12_1 => "12_1",
                D3D_FEATURE_LEVEL_12_0 => "12_0",
                D3D_FEATURE_LEVEL_11_1 => "11_1",
                D3D_FEATURE_LEVEL_11_0 => "11_0",
                _ => {
                    return json!({
                        "status": "unexpected_value",
                        "raw": result.MaxSupportedFeatureLevel.0,
                    });
                }
            };
            json!({"status": "available", "highest": name})
        }
        Err(DXGI_ERROR_UNSUPPORTED) => json!({"status": "unsupported"}),
        Err(error) => query_failed(error),
    }
}

const SHADER_MODELS: [D3D_SHADER_MODEL; 11] = [
    D3D_SHADER_MODEL_6_9,
    D3D_SHADER_MODEL_6_8,
    D3D_SHADER_MODEL_6_7,
    D3D_SHADER_MODEL_6_6,
    D3D_SHADER_MODEL_6_5,
    D3D_SHADER_MODEL_6_4,
    D3D_SHADER_MODEL_6_3,
    D3D_SHADER_MODEL_6_2,
    D3D_SHADER_MODEL_6_1,
    D3D_SHADER_MODEL_6_0,
    D3D_SHADER_MODEL_5_1,
];

fn shader_model(device: &ID3D12Device) -> Result<(D3D_SHADER_MODEL, D3D_SHADER_MODEL), HRESULT> {
    probe_shader_model(|ceiling| {
        check(
            device,
            D3D12_FEATURE_DATA_SHADER_MODEL {
                HighestShaderModel: ceiling,
            },
        )
        .map(|result| result.HighestShaderModel)
    })
}

fn probe_shader_model(
    mut probe: impl FnMut(D3D_SHADER_MODEL) -> Result<D3D_SHADER_MODEL, HRESULT>,
) -> Result<(D3D_SHADER_MODEL, D3D_SHADER_MODEL), HRESULT> {
    // The runtime rejects unrecognized inputs with E_INVALIDARG. A successful
    // response already caps the result at the requested model.
    for ceiling in SHADER_MODELS {
        match probe(ceiling) {
            Ok(highest) => return Ok((highest, ceiling)),
            Err(E_INVALIDARG) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(E_INVALIDARG)
}

fn shader_model_version(model: D3D_SHADER_MODEL) -> Option<String> {
    (model != D3D_SHADER_MODEL_NONE).then(|| format!("{}.{}", model.0 >> 4, model.0 & 0xf))
}

#[cfg(feature = "stage")]
pub(crate) fn require_stage_shaders(device: &ID3D12Device) -> anyhow::Result<()> {
    // Only ask for the model used by the shipped stage pipelines.
    let result = check(
        device,
        D3D12_FEATURE_DATA_SHADER_MODEL {
            HighestShaderModel: D3D_SHADER_MODEL_6_0,
        },
    );
    stage_support(result.map(|data| data.HighestShaderModel))
}

#[cfg(feature = "stage")]
fn stage_support(model: Result<D3D_SHADER_MODEL, HRESULT>) -> anyhow::Result<()> {
    let model = model.map_err(|code| {
        anyhow::anyhow!("Cannot verify Shader Model 6.0 for the D3D12 stage ({code:?}). Check Windows and the graphics driver.")
    })?;
    anyhow::ensure!(
        model.0 >= D3D_SHADER_MODEL_6_0.0,
        "The D3D12 stage requires Shader Model 6.0. The adapter reports {}.",
        shader_model_version(model)
            .as_deref()
            .unwrap_or("no shader support")
    );
    Ok(())
}

#[cfg(all(test, feature = "stage"))]
#[test]
fn stage_requires_its_shader_model_even_when_device_creation_succeeded() {
    stage_support(Ok(D3D_SHADER_MODEL_6_0)).unwrap();
    stage_support(Ok(D3D_SHADER_MODEL_6_7)).unwrap();
    let below = stage_support(Ok(D3D_SHADER_MODEL_5_1))
        .unwrap_err()
        .to_string();
    assert!(below.contains("6.0") && below.contains("5.1"));
    assert!(stage_support(Ok(D3D_SHADER_MODEL_NONE)).is_err());
    let failed = stage_support(Err(E_INVALIDARG)).unwrap_err().to_string();
    assert!(failed.contains("Cannot verify") && failed.contains("6.0"));
}

fn direct_descriptor_indexing(
    shader: Result<(D3D_SHADER_MODEL, D3D_SHADER_MODEL), HRESULT>,
    binding: Result<D3D12_RESOURCE_BINDING_TIER, HRESULT>,
) -> Value {
    // SM 6.6 dynamic resources require Tier 3 and the corresponding global
    // root signature flags on the PSO. This check covers hardware support.
    let shader_supported = shader.map(|(highest, _)| highest.0 >= D3D_SHADER_MODEL_6_6.0);
    let binding_supported = binding.map(|tier| tier.0 >= D3D12_RESOURCE_BINDING_TIER_3.0);
    let status = match (shader_supported, binding_supported) {
        (Ok(false), _) | (_, Ok(false)) => "unsupported",
        (Ok(true), Ok(true)) => "supported",
        _ => "prerequisite_unavailable",
    };
    json!({
        "status": status,
        "required_shader_model": "6.6",
        "required_resource_binding_tier": 3,
        "required_root_signature_flags": {
            "resource_heap": "CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED",
            "sampler_heap": "SAMPLER_HEAP_DIRECTLY_INDEXED",
        },
    })
}

fn formats(device: &ID3D12Device) -> Value {
    let formats = [
        ("R16G16B16A16_FLOAT", DXGI_FORMAT_R16G16B16A16_FLOAT),
        ("R10G10B10A2_UNORM", DXGI_FORMAT_R10G10B10A2_UNORM),
        ("B8G8R8A8_UNORM", DXGI_FORMAT_B8G8R8A8_UNORM),
        ("B8G8R8A8_UNORM_SRGB", DXGI_FORMAT_B8G8R8A8_UNORM_SRGB),
        ("R8G8B8A8_UNORM", DXGI_FORMAT_R8G8B8A8_UNORM),
        ("R8G8B8A8_UNORM_SRGB", DXGI_FORMAT_R8G8B8A8_UNORM_SRGB),
        ("R32_TYPELESS", DXGI_FORMAT_R32_TYPELESS),
        ("D32_FLOAT", DXGI_FORMAT_D32_FLOAT),
        ("R32_FLOAT", DXGI_FORMAT_R32_FLOAT),
        ("BC3_UNORM", DXGI_FORMAT_BC3_UNORM),
        ("BC3_UNORM_SRGB", DXGI_FORMAT_BC3_UNORM_SRGB),
        ("BC5_UNORM", DXGI_FORMAT_BC5_UNORM),
        ("BC5_SNORM", DXGI_FORMAT_BC5_SNORM),
    ];
    Value::Object(
        formats
            .into_iter()
            .map(|(name, format)| (name.to_owned(), format_support(device, format)))
            .collect(),
    )
}

fn format_support(device: &ID3D12Device, format: DXGI_FORMAT) -> Value {
    let support = check(
        device,
        D3D12_FEATURE_DATA_FORMAT_SUPPORT {
            Format: format,
            ..Default::default()
        },
    );
    let samples = check(
        device,
        D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS {
            Format: format,
            SampleCount: 4,
            Flags: D3D12_MULTISAMPLE_QUALITY_LEVELS_FLAG_NONE,
            ..Default::default()
        },
    );
    json!({
        "uses": report(support, false, |format| {
            let support1 = format.Support1;
            let support2 = format.Support2;
            json!({
                "status": support_status(
                    support1 != D3D12_FORMAT_SUPPORT1_NONE || support2 != D3D12_FORMAT_SUPPORT2_NONE
                ),
                "support1_bits": support1.0 as u32,
                "support2_bits": support2.0 as u32,
                "texture_2d": support1.contains(D3D12_FORMAT_SUPPORT1_TEXTURE2D),
                "mip": support1.contains(D3D12_FORMAT_SUPPORT1_MIP),
                "shader_load": support1.contains(D3D12_FORMAT_SUPPORT1_SHADER_LOAD),
                "shader_sample": support1.contains(D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE),
                "comparison_sample": support1.contains(D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE_COMPARISON),
                "comparison_gather": support1.contains(D3D12_FORMAT_SUPPORT1_SHADER_GATHER_COMPARISON),
                "render_target": support1.contains(D3D12_FORMAT_SUPPORT1_RENDER_TARGET),
                "blendable": support1.contains(D3D12_FORMAT_SUPPORT1_BLENDABLE),
                "depth_stencil": support1.contains(D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL),
                "display": support1.contains(D3D12_FORMAT_SUPPORT1_DISPLAY),
                "multisample_render_target": support1.contains(D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET),
                "multisample_load": support1.contains(D3D12_FORMAT_SUPPORT1_MULTISAMPLE_LOAD),
                "multisample_resolve": support1.contains(D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE),
                "typed_uav_load": support2.contains(D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD),
                "typed_uav_store": support2.contains(D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE),
            })
        }),
        "msaa_4x": report(samples, false, |samples| json!({
            "status": support_status(samples.NumQualityLevels != 0),
            "quality_levels": samples.NumQualityLevels,
        })),
    })
}

fn memory_info(
    adapter: &IDXGIAdapter4,
    node: u32,
    segment: DXGI_MEMORY_SEGMENT_GROUP,
) -> windows::core::Result<DXGI_QUERY_VIDEO_MEMORY_INFO> {
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: The node is zero or an enumerated device node. The call gets
    // writable storage of the exact structure the call expects.
    unsafe { adapter.QueryVideoMemoryInfo(node, segment, &mut info) }?;
    Ok(info)
}

#[cfg(feature = "forest")]
pub(crate) fn available_local(adapter: &IDXGIAdapter4) -> Option<u64> {
    let info = memory_info(adapter, 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL).ok()?;
    Some(info.Budget.saturating_sub(info.CurrentUsage))
}

fn video_memory(adapter: &IDXGIAdapter4, node: u32, segment: DXGI_MEMORY_SEGMENT_GROUP) -> Value {
    report(
        memory_info(adapter, node, segment).map_err(|error| error.code()),
        false,
        |info| {
            json!({
                "status": "available",
                "budget_bytes": info.Budget,
                "current_usage_bytes": info.CurrentUsage,
                "available_for_reservation_bytes": info.AvailableForReservation,
                "current_reservation_bytes": info.CurrentReservation,
            })
        },
    )
}

fn support_status(supported: bool) -> &'static str {
    if supported {
        "supported"
    } else {
        "unsupported"
    }
}

fn tier_status(tier: i32) -> Value {
    json!({"status": support_status(tier != 0), "tier_raw": tier})
}

fn query_failed(error: HRESULT) -> Value {
    json!({"status": "query_failed", "hresult": format!("{:#010x}", error.0 as u32)})
}

fn report<T>(
    result: Result<T, HRESULT>,
    can_be_unknown_to_runtime: bool,
    success: impl FnOnce(T) -> Value,
) -> Value {
    match result {
        Ok(value) => success(value),
        // With the typed selector and size fixed, E_INVALIDARG for these
        // optional probes indicates that the runtime cannot answer the query.
        Err(E_INVALIDARG) if can_be_unknown_to_runtime => {
            json!({"status": "unavailable_in_runtime", "hresult": format!("{:#010x}", E_INVALIDARG.0 as u32)})
        }
        Err(error) => query_failed(error),
    }
}

/// # Safety
/// Implementors must match the Windows C data structure for the associated feature.
unsafe trait FeatureData {
    const FEATURE: D3D12_FEATURE;
}

macro_rules! feature_data {
    ($($data:ty => $feature:ident),+ $(,)?) => {
        $(
        // SAFETY: The association below follows the Win32 feature definition.
        unsafe impl FeatureData for $data {
            const FEATURE: D3D12_FEATURE = $feature;
        })+
    };
}

feature_data! {
    D3D12_FEATURE_DATA_ARCHITECTURE1 => D3D12_FEATURE_ARCHITECTURE1,
    D3D12_FEATURE_DATA_D3D12_OPTIONS => D3D12_FEATURE_D3D12_OPTIONS,
    D3D12_FEATURE_DATA_D3D12_OPTIONS1 => D3D12_FEATURE_D3D12_OPTIONS1,
    D3D12_FEATURE_DATA_D3D12_OPTIONS7 => D3D12_FEATURE_D3D12_OPTIONS7,
    D3D12_FEATURE_DATA_D3D12_OPTIONS12 => D3D12_FEATURE_D3D12_OPTIONS12,
    D3D12_FEATURE_DATA_D3D12_OPTIONS16 => D3D12_FEATURE_D3D12_OPTIONS16,
    D3D12_FEATURE_DATA_D3D12_OPTIONS21 => D3D12_FEATURE_D3D12_OPTIONS21,
    D3D12_FEATURE_DATA_FEATURE_LEVELS => D3D12_FEATURE_FEATURE_LEVELS,
    D3D12_FEATURE_DATA_FORMAT_SUPPORT => D3D12_FEATURE_FORMAT_SUPPORT,
    D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS => D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS,
    D3D12_FEATURE_DATA_SHADER_MODEL => D3D12_FEATURE_SHADER_MODEL,
}

fn check<T: FeatureData>(device: &ID3D12Device, mut data: T) -> Result<T, HRESULT> {
    // SAFETY: Each private FeatureData implementation pairs the documented
    // feature tag with its generated Win32 C layout. The input fields are
    // initialized by the caller, including the static feature level array.
    unsafe {
        device.CheckFeatureSupport(
            T::FEATURE,
            ptr::from_mut(&mut data).cast(),
            size_of::<T>() as u32,
        )
    }
    .map_err(|error| error.code())?;
    Ok(data)
}
