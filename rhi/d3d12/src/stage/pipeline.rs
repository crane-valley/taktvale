//! Pipeline state for the native procedural stage.
use super::{
    HUD_PS, HUD_VS, LAMP_VS, LINEAR_GROUND_PS, LINEAR_PLAIN_PS, Materials, PAINTED_COURT_PS,
    PAINTED_PS, PAINTED_TRAIL_PS, PARTICLE_PS, PHOTO, RESOLVE_PS, RESOLVE_VS, SCENE_PS, SCENE_VS,
    SETTLEMENT_LOCAL_PS, SETTLEMENT_PS, SETTLEMENT_SUN_VS, SETTLEMENT_VS, SUN_VS, Sampling,
    Settings, Shading, VALLEY_PS, VALLEY_TRAIL_PS,
};
use crate::library::{Cache, Recipe, Report};
use anyhow::{Context, Result, ensure};
use std::{
    mem::ManuallyDrop,
    slice,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{BOOL, FALSE, TRUE},
        Graphics::{Direct3D::ID3DBlob, Direct3D12::*, Dxgi::Common::*},
    },
    core::{PCSTR, s},
};

#[cfg(test)]
mod tests;

pub(super) struct Pipeline {
    pub root: ID3D12RootSignature,
    pub(super) report: Report,
    pub(super) slot: u8,
    pub(super) scene_dxil_bytes: usize,
    pub depth: ID3D12PipelineState,
    pub lamp: Option<ID3D12PipelineState>,
    pub scene: ID3D12PipelineState,
    pub particles: Option<ID3D12PipelineState>,
    pub overlay: ID3D12PipelineState,
    pub resolve: Option<ID3D12PipelineState>,
}

pub(super) struct Setup {
    pub pipelines: Duration,
    pub scene: Duration,
    pub owner: Duration,
    pub wait: Duration,
    pub threads: usize,
}

/// Freeze shader selection before opening the matching pipeline library.
#[derive(Clone, Copy)]
pub(super) struct Program {
    settings: Settings,
    lamp: bool,
    scene: Pass,
    slot: u8,
}

impl Program {
    pub(super) fn new(settings: Settings, lamp: bool, materials: Materials) -> Self {
        // Bit 5 distinguishes reduced material sets. The lamp bit already
        // separates the no-cube shader from its shadow-capable counterpart.
        const REDUCED: u8 = 1 << 5;
        let (scene, style) = match (settings.shading, lamp, materials) {
            (Shading::Linear, false, Materials::NoSky) => (Pass::LinearPlain, REDUCED),
            (Shading::Linear, true, Materials::NoSky) => (Pass::LinearGround, REDUCED),
            (Shading::Linear, _, _) => (Pass::Scene, 0),
            (Shading::Painted, false, Materials::NoTrail) => (Pass::PaintedCourt, 1 | REDUCED),
            (Shading::Painted, false, _) => (Pass::PaintedTrail, 1),
            (Shading::Painted, true, _) => (Pass::Painted, 1),
            (Shading::Settlement, _, Materials::NoTrail) => (Pass::SettlementLocal, 2 | REDUCED),
            (Shading::Settlement, _, _) => (Pass::Settlement, 2),
            (Shading::Valley { .. }, false, _) => (Pass::ValleyTrail, 3),
            (Shading::Valley { .. }, true, _) => (Pass::Valley, 3),
        };
        Self {
            settings,
            lamp,
            scene,
            slot: style | u8::from(settings.sampling == Sampling::Four) << 2 | u8::from(lamp) << 3,
        }
    }

    pub(super) fn recipe(self, format: DXGI_FORMAT) -> Recipe {
        Recipe {
            directory: "Stage",
            prefix: "stage",
            revision: b"Stage PSO recipe 2",
            shaders: super::STAGE_DXIL_KEY,
            slot: self.slot | u8::from(format == crate::surface::OUTPUT) << 4,
            format,
        }
    }
}

impl Pipeline {
    pub(super) fn with_resources<T>(
        device: &ID3D12Device,
        format: DXGI_FORMAT,
        program: Program,
        allow_worker: bool,
        cache: Cache,
        resources: impl FnOnce() -> Result<T>,
    ) -> Result<(Self, T, Setup)> {
        let start = Instant::now();
        let Program {
            settings: Settings { sampling, shading },
            lamp,
            scene: scene_pass,
            ..
        } = program;
        ensure!(
            matches!(
                format,
                DXGI_FORMAT_B8G8R8A8_UNORM_SRGB | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
            ),
            "Unsupported stage sRGB target format {format:?}"
        );
        let settlement = shading == Shading::Settlement;
        let root = root(
            device,
            if settlement {
                Layout::Settlement
            } else {
                Layout::Scene
            },
        )?;
        let colour = if sampling == Sampling::Single {
            format
        } else {
            PHOTO
        };
        let depth_pass = if settlement {
            Pass::SettlementSun
        } else {
            Pass::Sun
        };
        let create = |pass, target, count| graphics(device, &root, pass, target, count, &cache);
        let depth = || create(depth_pass, format, 1);
        let compile_scene = || -> Result<_> {
            let begin = Instant::now();
            let scene = create(scene_pass, colour, sampling.count())?;
            let done = Instant::now();
            Ok((
                scene,
                done.duration_since(begin),
                done.duration_since(start),
            ))
        };
        let extras = || -> Result<_> {
            let particles = (shading == Shading::Painted)
                .then(|| create(Pass::Particles, colour, sampling.count()))
                .transpose()?;
            let overlay = create(Pass::Overlay, colour, sampling.count())?;
            let resolve = (sampling == Sampling::Four)
                .then(|| create(Pass::Resolve, format, 1))
                .transpose()?;
            let lamp = lamp.then(|| create(Pass::Lamp, format, 1)).transpose()?;
            Ok((particles, overlay, resolve, lamp))
        };
        // Give the longest compile a head start. Keep window setup and
        // command recording on this thread even if spawning fails.
        let (depth, scene, (particles, overlay, resolve, lamp), ready, timing) =
            std::thread::scope(|scope| -> Result<_> {
                let worker = if allow_worker {
                    std::thread::Builder::new()
                        .name("stage-scene".into())
                        .spawn_scoped(scope, compile_scene)
                        .ok()
                } else {
                    None
                };
                let Some(worker) = worker else {
                    let (d, (scene, scene_time, _), rest) = (depth()?, compile_scene()?, extras()?);
                    let pipelines = start.elapsed();
                    return Ok((
                        d,
                        scene,
                        rest,
                        resources()?,
                        Setup {
                            pipelines,
                            scene: scene_time,
                            owner: pipelines,
                            wait: pipelines,
                            threads: 1,
                        },
                    ));
                };
                // Join on every Result path, including resource creation failures.
                let others =
                    depth().and_then(|d| Ok((d, extras()?, start.elapsed(), resources()?)));
                let wait = Instant::now();
                let scene_result = worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("Stage pipeline worker panicked"))?;
                let wait = wait.elapsed();
                let (d, rest, owner, ready) = others?;
                let (scene, scene_time, compiled) = scene_result?;
                Ok((
                    d,
                    scene,
                    rest,
                    ready,
                    Setup {
                        pipelines: owner.max(compiled),
                        scene: scene_time,
                        owner,
                        wait,
                        threads: 2,
                    },
                ))
            })?;
        let states = [
            (depth_pass, Some(&depth)),
            (scene_pass, Some(&scene)),
            (Pass::Particles, particles.as_ref()),
            (Pass::Overlay, Some(&overlay)),
            (Pass::Resolve, resolve.as_ref()),
            (Pass::Lamp, lamp.as_ref()),
        ];
        let report = cache.finish_indexed(
            timing.threads,
            states
                .into_iter()
                .filter_map(|(pass, state)| state.map(|s| (pass as usize, s))),
        );
        Ok((
            Self {
                root,
                report,
                slot: program.recipe(format).slot,
                scene_dxil_bytes: scene_pass.shaders().1.expect("Scene pixel shader").len(),
                depth,
                lamp,
                scene,
                particles,
                overlay,
                resolve,
            },
            ready,
            timing,
        ))
    }
}

pub(super) fn textured(
    device: &ID3D12Device,
    format: DXGI_FORMAT,
    sampling: Sampling,
) -> Result<(ID3D12RootSignature, ID3D12PipelineState)> {
    let root = root(device, Layout::Textured)?;
    let format = if sampling == Sampling::Four {
        PHOTO
    } else {
        format
    };
    let state = graphics(
        device,
        &root,
        Pass::Textured,
        format,
        sampling.count(),
        &Cache::bypass("textured"),
    )?;
    Ok((root, state))
}

enum Layout {
    Scene,
    Settlement,
    Textured,
}

fn root(device: &ID3D12Device, layout: Layout) -> Result<ID3D12RootSignature> {
    let shadow = D3D12_DESCRIPTOR_RANGE {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
        NumDescriptors: 1,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: 0,
    };
    let local = D3D12_DESCRIPTOR_RANGE {
        BaseShaderRegister: 1,
        ..shadow
    };
    let texture = |range: &D3D12_DESCRIPTOR_RANGE| D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: 1,
                pDescriptorRanges: range,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
    };
    let compare = D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT,
        AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
        BorderColor: D3D12_STATIC_BORDER_COLOR_OPAQUE_WHITE,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
        ..Default::default()
    };
    let wind = D3D12_DESCRIPTOR_RANGE {
        BaseShaderRegister: 2,
        ..shadow
    };
    let base_colour = D3D12_DESCRIPTOR_RANGE {
        BaseShaderRegister: 3,
        ..shadow
    };
    let samplers = [
        compare,
        if matches!(layout, Layout::Textured) {
            D3D12_STATIC_SAMPLER_DESC {
                Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                AddressV: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                ShaderRegister: 2,
                ComparisonFunc: D3D12_COMPARISON_FUNC_ALWAYS,
                ..compare
            }
        } else {
            D3D12_STATIC_SAMPLER_DESC {
                Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
                ShaderRegister: 1,
                ComparisonFunc: D3D12_COMPARISON_FUNC_ALWAYS,
                ShaderVisibility: D3D12_SHADER_VISIBILITY_VERTEX,
                ..compare
            }
        },
    ];
    let parameters = [
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_CBV,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR {
                    ShaderRegister: 0,
                    RegisterSpace: 0,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
        texture(&shadow),
        texture(&local),
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 1,
                    RegisterSpace: 0,
                    Num32BitValues: 1,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_VERTEX,
        },
        if matches!(layout, Layout::Textured) {
            texture(&base_colour)
        } else {
            D3D12_ROOT_PARAMETER {
                ShaderVisibility: D3D12_SHADER_VISIBILITY_VERTEX,
                ..texture(&wind)
            }
        },
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 2,
                    RegisterSpace: 0,
                    Num32BitValues: 4,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
        },
    ];
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: match layout {
            Layout::Scene => 4,
            Layout::Settlement => 5,
            Layout::Textured => 6,
        },
        pParameters: parameters.as_ptr(),
        NumStaticSamplers: if matches!(layout, Layout::Scene) {
            1
        } else {
            2
        },
        pStaticSamplers: samplers.as_ptr(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
    };
    signature(device, &desc)
}

pub(super) fn signature(
    device: &ID3D12Device,
    desc: &D3D12_ROOT_SIGNATURE_DESC,
) -> Result<ID3D12RootSignature> {
    let mut signature = None;
    let mut diagnostics = None;
    // SAFETY: Both output pointers and the descriptors they depend on remain
    // live for this synchronous call.
    unsafe {
        D3D12SerializeRootSignature(
            desc,
            D3D_ROOT_SIGNATURE_VERSION_1_0,
            &mut signature,
            Some(&mut diagnostics),
        )
    }
    .with_context(|| {
        diagnostics.as_ref().map_or_else(
            || "Serialize stage root signature".to_owned(),
            |blob| {
                let details = String::from_utf8_lossy(blob_bytes(blob));
                format!(
                    "Serialize stage root signature: {}",
                    details.trim_end_matches('\0')
                )
            },
        )
    })?;
    let signature = signature.context("Missing serialized stage root signature")?;
    // SAFETY: The serialized root signature remains alive until creation returns.
    unsafe { device.CreateRootSignature(0, blob_bytes(&signature)) }
        .context("Create stage root signature")
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: The immutable byte range is owned by the live blob.
    unsafe {
        let size = blob.GetBufferSize();
        if size == 0 {
            return &[];
        }
        slice::from_raw_parts(blob.GetBufferPointer().cast(), size)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Discriminants are library names. Bump the recipe before changing their order.
enum Pass {
    Sun,
    SettlementSun,
    Lamp,
    Scene,
    Painted,
    Settlement,
    Valley,
    Particles,
    Overlay,
    Resolve,
    LinearGround,
    PaintedTrail,
    PaintedCourt,
    SettlementLocal,
    ValleyTrail,
    LinearPlain,
    Textured,
}

impl Pass {
    fn shaders(self) -> (&'static [u8], Option<&'static [u8]>) {
        match self {
            Self::Sun => (SUN_VS, None),
            Self::SettlementSun => (SETTLEMENT_SUN_VS, None),
            Self::Lamp => (LAMP_VS, None),
            Self::Scene => (SCENE_VS, Some(SCENE_PS)),
            Self::Settlement => (SETTLEMENT_VS, Some(SETTLEMENT_PS)),
            Self::Painted => (SCENE_VS, Some(PAINTED_PS)),
            Self::Valley => (SCENE_VS, Some(VALLEY_PS)),
            Self::Particles => (SCENE_VS, Some(PARTICLE_PS)),
            Self::Overlay => (HUD_VS, Some(HUD_PS)),
            Self::Resolve => (RESOLVE_VS, Some(RESOLVE_PS)),
            Self::LinearGround => (SCENE_VS, Some(LINEAR_GROUND_PS)),
            Self::PaintedTrail => (SCENE_VS, Some(PAINTED_TRAIL_PS)),
            Self::PaintedCourt => (SCENE_VS, Some(PAINTED_COURT_PS)),
            Self::SettlementLocal => (SETTLEMENT_VS, Some(SETTLEMENT_LOCAL_PS)),
            Self::ValleyTrail => (SCENE_VS, Some(VALLEY_TRAIL_PS)),
            Self::LinearPlain => (SCENE_VS, Some(LINEAR_PLAIN_PS)),
            Self::Textured => (SCENE_VS, Some(super::TEXTURED_PS)),
        }
    }
}

pub(super) fn bytecode(bytes: &'static [u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: bytes.as_ptr().cast(),
        BytecodeLength: bytes.len(),
    }
}

fn input_layout() -> [D3D12_INPUT_ELEMENT_DESC; 4] {
    let element = |name: PCSTR, format, offset| D3D12_INPUT_ELEMENT_DESC {
        SemanticName: name,
        SemanticIndex: 0,
        Format: format,
        InputSlot: 0,
        AlignedByteOffset: offset,
        InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
        InstanceDataStepRate: 0,
    };
    [
        element(s!("POSITION"), DXGI_FORMAT_R32G32B32_FLOAT, 0),
        element(s!("NORMAL"), DXGI_FORMAT_R32G32B32_FLOAT, 12),
        element(s!("COLOR"), DXGI_FORMAT_R32G32B32_FLOAT, 24),
        element(s!("TEXCOORD"), DXGI_FORMAT_R32_FLOAT, 36),
    ]
}

fn colour_blend(translucent: bool) -> D3D12_BLEND_DESC {
    let opaque = D3D12_RENDER_TARGET_BLEND_DESC {
        BlendEnable: FALSE,
        LogicOpEnable: FALSE,
        SrcBlend: D3D12_BLEND_ONE,
        DestBlend: D3D12_BLEND_ZERO,
        BlendOp: D3D12_BLEND_OP_ADD,
        SrcBlendAlpha: D3D12_BLEND_ONE,
        DestBlendAlpha: D3D12_BLEND_ZERO,
        BlendOpAlpha: D3D12_BLEND_OP_ADD,
        LogicOp: D3D12_LOGIC_OP_NOOP,
        RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let mut targets = [opaque; 8];
    if translucent {
        targets[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: TRUE,
            SrcBlend: D3D12_BLEND_SRC_ALPHA,
            DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
            SrcBlendAlpha: D3D12_BLEND_ZERO,
            DestBlendAlpha: D3D12_BLEND_ONE,
            RenderTargetWriteMask: (D3D12_COLOR_WRITE_ENABLE_RED.0
                | D3D12_COLOR_WRITE_ENABLE_GREEN.0
                | D3D12_COLOR_WRITE_ENABLE_BLUE.0) as u8,
            ..opaque
        };
    }
    D3D12_BLEND_DESC {
        RenderTarget: targets,
        ..Default::default()
    }
}

fn graphics(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    pass: Pass,
    format: DXGI_FORMAT,
    samples: u32,
    cache: &Cache,
) -> Result<ID3D12PipelineState> {
    let (vs, ps) = pass.shaders();
    let input = input_layout();
    let shadow = matches!(pass, Pass::Sun | Pass::SettlementSun | Pass::Lamp);
    let overlay = pass == Pass::Overlay;
    let no_depth = overlay || pass == Pass::Resolve;
    let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
    if !shadow {
        targets[0] = format;
    }
    let stencil = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
        StencilPassOp: D3D12_STENCIL_OP_KEEP,
        StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
    };
    let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        VS: bytecode(vs),
        PS: ps.map(bytecode).unwrap_or_default(),
        BlendState: colour_blend(overlay || pass == Pass::Particles),
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            FrontCounterClockwise: TRUE,
            DepthBias: if shadow { 2 } else { 0 },
            SlopeScaledDepthBias: if shadow { 1.5 } else { 0.0 },
            DepthClipEnable: TRUE,
            ConservativeRaster: D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF,
            ..Default::default()
        },
        DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: BOOL::from(!no_depth),
            DepthWriteMask: if no_depth || pass == Pass::Particles {
                D3D12_DEPTH_WRITE_MASK_ZERO
            } else {
                D3D12_DEPTH_WRITE_MASK_ALL
            },
            DepthFunc: if no_depth {
                D3D12_COMPARISON_FUNC_ALWAYS
            } else {
                D3D12_COMPARISON_FUNC_LESS_EQUAL
            },
            FrontFace: stencil,
            BackFace: stencil,
            ..Default::default()
        },
        InputLayout: if pass == Pass::Resolve {
            D3D12_INPUT_LAYOUT_DESC::default()
        } else {
            D3D12_INPUT_LAYOUT_DESC {
                pInputElementDescs: input.as_ptr(),
                NumElements: input.len() as u32,
            }
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        NumRenderTargets: u32::from(!shadow),
        RTVFormats: targets,
        DSVFormat: if no_depth {
            DXGI_FORMAT_UNKNOWN
        } else {
            DXGI_FORMAT_D32_FLOAT
        },
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: samples,
            Quality: 0,
        },
        ..Default::default()
    };
    let state = cache.indexed(pass as usize, |entry| {
        // SAFETY: The descriptor and any library name live through the synchronous
        // call. Only the scene pass can run on the worker, with its own name.
        unsafe {
            match entry {
                Some((library, name)) => library.LoadGraphicsPipeline(name, &desc),
                None => device.CreateGraphicsPipelineState(&desc),
            }
        }
    });
    drop(ManuallyDrop::into_inner(desc.pRootSignature));
    state.with_context(|| format!("Create stage {pass:?} pipeline"))
}
