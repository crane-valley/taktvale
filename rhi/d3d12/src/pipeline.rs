use super::{Shared, format::formats, memory::Core};
use std::{ffi::c_void, mem::ManuallyDrop};
use taktvale_gpu::*;
use windows::{
    Win32::Graphics::{Direct3D::*, Direct3D12::*, Dxgi::Common::*},
    core::s,
};

fn visibility(stages: Stages) -> D3D12_SHADER_VISIBILITY {
    match stages {
        Stages::VERTEX => D3D12_SHADER_VISIBILITY_VERTEX,
        Stages::FRAGMENT => D3D12_SHADER_VISIBILITY_PIXEL,
        _ => D3D12_SHADER_VISIBILITY_ALL,
    }
}
fn compare(c: Compare) -> D3D12_COMPARISON_FUNC {
    match c {
        Compare::Always => D3D12_COMPARISON_FUNC_ALWAYS,
        Compare::Less => D3D12_COMPARISON_FUNC_LESS,
        Compare::LessEqual => D3D12_COMPARISON_FUNC_LESS_EQUAL,
        Compare::Equal => D3D12_COMPARISON_FUNC_EQUAL,
        Compare::GreaterEqual => D3D12_COMPARISON_FUNC_GREATER_EQUAL,
        Compare::Greater => D3D12_COMPARISON_FUNC_GREATER,
    }
}
fn sampler(
    desc: &SamplerDesc,
    register: u32,
    space: u32,
    stages: Stages,
) -> D3D12_STATIC_SAMPLER_DESC {
    let linear = |f| i32::from(f == Filter::Linear);
    let bits = if desc.anisotropy > 1 {
        D3D12_FILTER_ANISOTROPIC.0
    } else {
        (linear(desc.filter) * D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT.0)
            | (linear(desc.mips) * D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR.0)
    };
    let compared = i32::from(desc.compare.is_some()) * D3D12_FILTER_COMPARISON_MIN_MAG_MIP_POINT.0;
    let address = match desc.address {
        Address::Clamp => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        Address::Repeat => D3D12_TEXTURE_ADDRESS_MODE_WRAP,
    };
    D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER(bits | compared),
        AddressU: address,
        AddressV: address,
        AddressW: address,
        MaxAnisotropy: desc.anisotropy as u32,
        ComparisonFunc: compare(desc.compare.unwrap_or(Compare::Always)),
        MaxLOD: f32::MAX,
        ShaderRegister: register,
        RegisterSpace: space,
        ShaderVisibility: visibility(stages),
        ..Default::default()
    }
}

#[derive(Clone)]
pub struct Root {
    pub signature: Shared<ID3D12RootSignature>,
    pub groups: [Option<u32>; GROUPS],
    pub data: Option<u32>,
    pub kind: DrawData,
}

pub fn root(
    core: &Core,
    name: &str,
    groups: [Option<&[Slot]>; GROUPS],
    data: DrawData,
) -> Result<Root> {
    let mut tables: Vec<(Vec<D3D12_DESCRIPTOR_RANGE1>, Stages)> = vec![];
    let (mut samplers, mut places) = (vec![], [None; GROUPS]);
    for (space, slots) in groups.into_iter().enumerate() {
        let Some(slots) = slots else { continue };
        let (mut ranges, mut seen) = (vec![], Stages::NONE);
        for slot in slots {
            let kind = match slot.binding {
                Binding::Sampler(desc) => {
                    samplers.push(sampler(
                        &desc,
                        slot.register as u32,
                        space as u32,
                        slot.stages,
                    ));
                    continue;
                }
                Binding::Constant { .. } => D3D12_DESCRIPTOR_RANGE_TYPE_CBV,
                Binding::StorageWrite { .. } | Binding::TextureWrite { .. } => {
                    D3D12_DESCRIPTOR_RANGE_TYPE_UAV
                }
                _ => D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            };
            seen |= slot.stages;
            ranges.push(D3D12_DESCRIPTOR_RANGE1 {
                RangeType: kind,
                NumDescriptors: 1,
                BaseShaderRegister: slot.register as u32,
                RegisterSpace: space as u32,
                Flags: D3D12_DESCRIPTOR_RANGE_FLAG_NONE,
                OffsetInDescriptorsFromTableStart: ranges.len() as u32,
            })
        }
        if !ranges.is_empty() {
            places[space] = Some(tables.len() as u32);
            tables.push((ranges, seen))
        }
    }
    let mut parameters: Vec<_> = tables
        .iter()
        .map(|(ranges, stages)| D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 {
                    NumDescriptorRanges: ranges.len() as u32,
                    pDescriptorRanges: ranges.as_ptr(),
                },
            },
            ShaderVisibility: visibility(*stages),
        })
        .collect();
    let place = parameters.len() as u32;
    let own = match data {
        DrawData::None => None,
        DrawData::Inline { bytes, stages } => Some(D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: GROUPS as u32,
                    Num32BitValues: bytes / 4,
                },
            },
            ShaderVisibility: visibility(stages),
        }),
        DrawData::Range { stages, .. } => Some(D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_CBV,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                    ShaderRegister: 0,
                    RegisterSpace: GROUPS as u32,
                    Flags: D3D12_ROOT_DESCRIPTOR_FLAG_NONE,
                },
            },
            ShaderVisibility: visibility(stages),
        }),
    };
    let data_place = own.map(|p| {
        parameters.push(p);
        place
    });
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumParameters: parameters.len() as u32,
                pParameters: parameters.as_ptr(),
                NumStaticSamplers: samplers.len() as u32,
                pStaticSamplers: samplers.as_ptr(),
                Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
            },
        },
    };
    let (mut blob, mut why) = (None::<ID3DBlob>, None::<ID3DBlob>);
    core.count();
    // SAFETY: All arrays outlive both calls. The blobs own what they point to.
    let signature = unsafe {
        let made = D3D12SerializeVersionedRootSignature(&desc, &mut blob, Some(&mut why));
        if let (Err(_), Some(why)) = (&made, &why) {
            let text = std::slice::from_raw_parts(
                why.GetBufferPointer().cast::<u8>(),
                why.GetBufferSize(),
            );
            return Err(Error::invalid(format!(
                "{name}: {}",
                String::from_utf8_lossy(text)
            )));
        }
        made.map_err(|e| core.fault(name, e))?;
        let blob = blob.ok_or_else(|| Error::invalid("no root signature came back"))?;
        let bytes =
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        core.device.0.CreateRootSignature(0, bytes)
    }
    .map_err(|e| core.fault(name, e))?;
    Ok(Root {
        signature: Shared(signature),
        groups: places,
        data: data_place,
        kind: data,
    })
}

fn factor(f: Factor) -> D3D12_BLEND {
    match f {
        Factor::Zero => D3D12_BLEND_ZERO,
        Factor::One => D3D12_BLEND_ONE,
        Factor::SrcAlpha => D3D12_BLEND_SRC_ALPHA,
        Factor::OneMinusSrcAlpha => D3D12_BLEND_INV_SRC_ALPHA,
        Factor::DstAlpha => D3D12_BLEND_DEST_ALPHA,
        Factor::OneMinusDstAlpha => D3D12_BLEND_INV_DEST_ALPHA,
    }
}
fn mix(op: BlendOp) -> (D3D12_BLEND, D3D12_BLEND, D3D12_BLEND_OP) {
    match op {
        BlendOp::Add { src, dst } => (factor(src), factor(dst), D3D12_BLEND_OP_ADD),
        BlendOp::Min => (D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_MIN),
        BlendOp::Max => (D3D12_BLEND_ONE, D3D12_BLEND_ONE, D3D12_BLEND_OP_MAX),
    }
}
fn vertex_format(f: VertexFormat) -> DXGI_FORMAT {
    match f {
        VertexFormat::F32 => DXGI_FORMAT_R32_FLOAT,
        VertexFormat::F32x2 => DXGI_FORMAT_R32G32_FLOAT,
        VertexFormat::F32x3 => DXGI_FORMAT_R32G32B32_FLOAT,
        VertexFormat::F32x4 => DXGI_FORMAT_R32G32B32A32_FLOAT,
        VertexFormat::U32 => DXGI_FORMAT_R32_UINT,
        VertexFormat::U8x4 => DXGI_FORMAT_R8G8B8A8_UINT,
        VertexFormat::Unorm8x4 => DXGI_FORMAT_R8G8B8A8_UNORM,
        VertexFormat::Snorm8x4 => DXGI_FORMAT_R8G8B8A8_SNORM,
        VertexFormat::Snorm16x4 => DXGI_FORMAT_R16G16B16A16_SNORM,
    }
}
fn code(shader: &Shader) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: shader.code.as_ptr().cast::<c_void>(),
        BytecodeLength: shader.code.len(),
    }
}

pub fn graphics(
    core: &Core,
    root: &ID3D12RootSignature,
    desc: &PipelineDesc,
) -> Result<ID3D12PipelineState> {
    let mut elements = vec![];
    for (slot, stream) in desc.streams.iter().enumerate() {
        let (class, step) = match stream.rate {
            Rate::Vertex => (D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0),
            Rate::Instance => (D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1),
        };
        for a in stream.attributes {
            elements.push(D3D12_INPUT_ELEMENT_DESC {
                SemanticName: s!("ATTR"),
                SemanticIndex: a.location,
                Format: vertex_format(a.format),
                InputSlot: slot as u32,
                AlignedByteOffset: a.offset,
                InputSlotClass: class,
                InstanceDataStepRate: step,
            })
        }
    }
    let format = |f| {
        let known = formats(f).map(|f| f.target);
        known.ok_or_else(|| Error::unsupported(format!("{}: {f:?}", desc.name)))
    };
    let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
    let mut blend = D3D12_BLEND_DESC {
        IndependentBlendEnable: (desc.outputs.colors.len() > 1).into(),
        ..Default::default()
    };
    let outputs = desc.outputs;
    for (i, (color, mixed)) in outputs.colors.iter().zip(desc.blends).enumerate() {
        targets[i] = format(*color)?;
        let to = &mut blend.RenderTarget[i];
        to.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
        if let Some(b) = mixed {
            to.BlendEnable = true.into();
            (to.SrcBlend, to.DestBlend, to.BlendOp) = mix(b.color);
            (to.SrcBlendAlpha, to.DestBlendAlpha, to.BlendOpAlpha) = mix(b.alpha)
        }
    }
    let mut depth = D3D12_DEPTH_STENCIL_DESC::default();
    let mut raster = D3D12_RASTERIZER_DESC {
        FillMode: D3D12_FILL_MODE_SOLID,
        CullMode: match desc.cull {
            Cull::None => D3D12_CULL_MODE_NONE,
            Cull::Front => D3D12_CULL_MODE_FRONT,
            Cull::Back => D3D12_CULL_MODE_BACK,
        },
        FrontCounterClockwise: true.into(),
        DepthClipEnable: true.into(),
        MultisampleEnable: (outputs.samples > 1).into(),
        ..Default::default()
    };
    let depth_format = outputs.depth.map_or(Ok(DXGI_FORMAT_UNKNOWN), format)?;
    if let Some(d) = desc.depth {
        depth.DepthEnable = true.into();
        depth.DepthFunc = compare(d.compare);
        depth.DepthWriteMask = if d.write {
            D3D12_DEPTH_WRITE_MASK_ALL
        } else {
            D3D12_DEPTH_WRITE_MASK_ZERO
        };
        raster.DepthBias = d.bias.0;
        raster.SlopeScaledDepthBias = d.bias.1
    }
    let state = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        // SAFETY: A borrowed pointer that the description never releases.
        pRootSignature: unsafe { std::mem::transmute_copy::<_, ManuallyDrop<_>>(root) },
        VS: code(&desc.vertex),
        PS: desc.fragment.as_ref().map(code).unwrap_or_default(),
        BlendState: blend,
        SampleMask: u32::MAX,
        RasterizerState: raster,
        DepthStencilState: depth,
        InputLayout: D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: elements.as_ptr(),
            NumElements: elements.len() as u32,
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        NumRenderTargets: outputs.colors.len() as u32,
        RTVFormats: targets,
        DSVFormat: depth_format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: outputs.samples,
            Quality: 0,
        },
        ..Default::default()
    };
    core.count();
    // SAFETY: The shaders and the input layout outlive the call.
    unsafe { core.device.0.CreateGraphicsPipelineState(&state) }
        .map_err(|e| core.fault(desc.name, e))
}
pub fn compute(
    core: &Core,
    root: &ID3D12RootSignature,
    desc: &ComputePipelineDesc,
) -> Result<ID3D12PipelineState> {
    let state = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        // SAFETY: A borrowed pointer that the description never releases.
        pRootSignature: unsafe { std::mem::transmute_copy::<_, ManuallyDrop<_>>(root) },
        CS: code(&desc.shader),
        ..Default::default()
    };
    core.count();
    // SAFETY: The shader outlives the call.
    unsafe { core.device.0.CreateComputePipelineState(&state) }
        .map_err(|e| core.fault(desc.name, e))
}
