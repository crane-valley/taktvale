use super::{ALPHA, CAPTURE, CONTROLLED, FETCH, FOOTPRINT, READ_MASKS, SAMPLE_VIEW, SCREEN};
use crate::objects::model_input;
use anyhow::{Context, Result};
use std::{mem::ManuallyDrop, slice};
use windows::Win32::{
    Foundation::TRUE,
    Graphics::{Direct3D::ID3DBlob, Direct3D12::*, Dxgi::Common::*},
};

pub(super) struct Pipeline {
    pub root: ID3D12RootSignature,
    pub state: ID3D12PipelineState,
}

impl Pipeline {
    pub fn fetch(device: &ID3D12Device) -> Result<Self> {
        let root = root(
            device,
            &[descriptor(D3D12_ROOT_PARAMETER_TYPE_CBV, 0)],
            &[],
            D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
        )?;
        let state = graphics(
            device,
            &root,
            &model_input(),
            Graphics {
                vertex: FETCH,
                pixel: CAPTURE,
                format: DXGI_FORMAT_R32G32B32A32_UINT,
                topology: D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT,
                samples: 1,
                alpha_to_coverage: false,
            },
        )?;
        Ok(Self { root, state })
    }

    pub fn sample(device: &ID3D12Device) -> Result<Self> {
        compute(device, 0, 1, &[], SAMPLE_VIEW)
    }

    pub fn gradient(device: &ID3D12Device) -> Result<Self> {
        compute(
            device,
            0,
            1,
            &[sampler(2, 1), sampler(3, 2), sampler(4, 8)],
            FOOTPRINT,
        )
    }

    pub fn masks(device: &ID3D12Device) -> Result<Self> {
        compute(device, 3, 4, &[], READ_MASKS)
    }

    pub fn coverage(device: &ID3D12Device, hardware: bool) -> Result<Self> {
        let range = srv_range(0);
        let root = root(
            device,
            &[table(&range)],
            &[sampler(1, 1), sampler(2, 8)],
            D3D12_ROOT_SIGNATURE_FLAG_NONE,
        )?;
        let state = graphics(
            device,
            &root,
            &[],
            Graphics {
                vertex: SCREEN,
                pixel: if hardware { ALPHA } else { CONTROLLED },
                format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                topology: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                samples: 4,
                alpha_to_coverage: hardware,
            },
        )?;
        Ok(Self { root, state })
    }
}

struct Graphics {
    vertex: &'static [u8],
    pixel: &'static [u8],
    format: DXGI_FORMAT,
    topology: D3D12_PRIMITIVE_TOPOLOGY_TYPE,
    samples: u32,
    alpha_to_coverage: bool,
}

fn graphics(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    input: &[D3D12_INPUT_ELEMENT_DESC],
    spec: Graphics,
) -> Result<ID3D12PipelineState> {
    let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
    targets[0] = spec.format;
    let opaque = D3D12_RENDER_TARGET_BLEND_DESC {
        SrcBlend: D3D12_BLEND_ONE,
        DestBlend: D3D12_BLEND_ZERO,
        BlendOp: D3D12_BLEND_OP_ADD,
        SrcBlendAlpha: D3D12_BLEND_ONE,
        DestBlendAlpha: D3D12_BLEND_ZERO,
        BlendOpAlpha: D3D12_BLEND_OP_ADD,
        LogicOp: D3D12_LOGIC_OP_NOOP,
        RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
        ..Default::default()
    };
    let stencil = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
        StencilPassOp: D3D12_STENCIL_OP_KEEP,
        StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
    };
    let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        VS: bytecode(spec.vertex),
        PS: bytecode(spec.pixel),
        BlendState: D3D12_BLEND_DESC {
            RenderTarget: [opaque; 8],
            AlphaToCoverageEnable: spec.alpha_to_coverage.into(),
            ..Default::default()
        },
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: TRUE,
            MultisampleEnable: (spec.samples > 1).into(),
            ConservativeRaster: D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF,
            ..Default::default()
        },
        DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
            DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ZERO,
            DepthFunc: D3D12_COMPARISON_FUNC_ALWAYS,
            FrontFace: stencil,
            BackFace: stencil,
            ..Default::default()
        },
        InputLayout: D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: if input.is_empty() {
                std::ptr::null()
            } else {
                input.as_ptr()
            },
            NumElements: input.len() as u32,
        },
        PrimitiveTopologyType: spec.topology,
        NumRenderTargets: 1,
        RTVFormats: targets,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: spec.samples,
            Quality: 0,
        },
        ..Default::default()
    };
    // SAFETY: The input elements, root signature and bytecode remain valid
    // through the synchronous pipeline creation call.
    let state = unsafe { device.CreateGraphicsPipelineState(&desc) };
    drop(ManuallyDrop::into_inner(desc.pRootSignature));
    state.context("Create probe graphics PSO")
}

fn srv_range(register: u32) -> D3D12_DESCRIPTOR_RANGE {
    D3D12_DESCRIPTOR_RANGE {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
        NumDescriptors: 1,
        BaseShaderRegister: register,
        ..Default::default()
    }
}

fn table(range: &D3D12_DESCRIPTOR_RANGE) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: 1,
                pDescriptorRanges: range,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn sampler(register: u32, anisotropy: u32) -> D3D12_STATIC_SAMPLER_DESC {
    D3D12_STATIC_SAMPLER_DESC {
        Filter: if anisotropy > 1 {
            D3D12_FILTER_ANISOTROPIC
        } else {
            D3D12_FILTER_MIN_MAG_MIP_LINEAR
        },
        AddressU: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
        AddressV: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        MaxAnisotropy: anisotropy,
        ComparisonFunc: D3D12_COMPARISON_FUNC_ALWAYS,
        BorderColor: D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK,
        MaxLOD: 32.0,
        ShaderRegister: register,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        ..Default::default()
    }
}

fn compute(
    device: &ID3D12Device,
    srv: u32,
    uav: u32,
    samplers: &[D3D12_STATIC_SAMPLER_DESC],
    shader: &'static [u8],
) -> Result<Pipeline> {
    let range = srv_range(srv);
    let root = root(
        device,
        &[
            table(&range),
            descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, uav),
        ],
        samplers,
        D3D12_ROOT_SIGNATURE_FLAG_NONE,
    )?;
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        CS: bytecode(shader),
        ..Default::default()
    };
    // SAFETY: The root signature and bytecode remain valid through the
    // synchronous pipeline creation call.
    let state = unsafe { device.CreateComputePipelineState(&desc) };
    drop(ManuallyDrop::into_inner(desc.pRootSignature));
    Ok(Pipeline {
        root,
        state: state.context("Create probe compute PSO")?,
    })
}

fn descriptor(kind: D3D12_ROOT_PARAMETER_TYPE, register: u32) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: kind,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR {
                ShaderRegister: register,
                RegisterSpace: 0,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn bytecode(bytes: &'static [u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: bytes.as_ptr().cast(),
        BytecodeLength: bytes.len(),
    }
}

fn root(
    device: &ID3D12Device,
    params: &[D3D12_ROOT_PARAMETER],
    samplers: &[D3D12_STATIC_SAMPLER_DESC],
    flags: D3D12_ROOT_SIGNATURE_FLAGS,
) -> Result<ID3D12RootSignature> {
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: samplers.len() as u32,
        pStaticSamplers: if samplers.is_empty() {
            std::ptr::null()
        } else {
            samplers.as_ptr()
        },
        Flags: flags,
    };
    let mut signature = None;
    let mut diagnostics = None;
    // SAFETY: Parameter descriptors and their ranges, plus writable output
    // pointers, remain live throughout the synchronous serialization.
    unsafe {
        D3D12SerializeRootSignature(
            &desc,
            D3D_ROOT_SIGNATURE_VERSION_1_0,
            &mut signature,
            Some(&mut diagnostics),
        )
    }
    .with_context(|| {
        diagnostics.as_ref().map_or_else(
            || "Serialize probe root signature".into(),
            |blob| {
                String::from_utf8_lossy(blob_bytes(blob))
                    .trim_end_matches('\0')
                    .to_owned()
            },
        )
    })?;
    let signature = signature.context("Missing serialized probe root signature")?;
    // SAFETY: The serialized blob remains live until the call returns.
    unsafe { device.CreateRootSignature(0, blob_bytes(&signature)) }
        .context("Create probe root signature")
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: The live blob owns the immutable allocation for the indicated length.
    unsafe {
        let size = blob.GetBufferSize();
        if size == 0 {
            &[]
        } else {
            slice::from_raw_parts(blob.GetBufferPointer().cast(), size)
        }
    }
}
