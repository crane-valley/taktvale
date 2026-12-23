use super::{
    library::{Cache, States},
    shader,
};
use crate::objects::model_input;
use anyhow::{Context, Result, ensure};
use std::mem::ManuallyDrop;
use windows::Win32::{
    Foundation::{BOOL, FALSE, TRUE},
    Graphics::{Direct3D12::*, Dxgi::Common::*},
};

mod layout;
pub(crate) use layout::{Bindings, Register};

pub(crate) const HDR: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
pub(crate) const DEPTH: DXGI_FORMAT = DXGI_FORMAT_D32_FLOAT;
pub(crate) const MSAA: u32 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pass {
    Shadow,
    BounceSource,
    Gather,
    ReturnLight,
    Reflection,
    ReflectionSky,
    Scene,
    Sky,
    SimulateEffects,
    Embers,
    SpriteColour,
    Scatter,
    Finish,
    Film,
    Focus,
    Terrain,
    TerrainMirror,
    Plants,
    PlantsMirror,
    SolidShadow,
    Accumulate,
    TrackProps,
    TrackPlants,
    TrackTerrain,
}

pub(crate) struct Pipeline {
    pub(crate) root: ID3D12RootSignature,
    pub(crate) state: ID3D12PipelineState,
    pub(crate) remaining_samples: Option<ID3D12PipelineState>,
    pub(crate) bindings: Bindings,
}

#[derive(Clone, Copy, PartialEq)]
enum Depth {
    Off,
    Read,
    Write,
    Shadow,
}

#[derive(Clone, Copy)]
struct Draw {
    vertex: &'static str,
    pixel: Option<&'static str>,
    depth: Depth,
    color: DXGI_FORMAT,
    samples: u32,
    particles: bool,
    alpha_to_coverage: bool,
    motion: bool,
}

impl Pass {
    pub(super) fn shaders(
        self,
        output: DXGI_FORMAT,
    ) -> Option<(&'static str, Option<&'static str>)> {
        self.draw(output).map(|draw| (draw.vertex, draw.pixel))
    }

    fn draw(self, output: DXGI_FORMAT) -> Option<Draw> {
        use Pass::*;
        let (vertex, pixel, depth, color, samples) = match self {
            Shadow | SolidShadow => ("model", "occlude", Depth::Shadow, DXGI_FORMAT_UNKNOWN, 1),
            BounceSource => ("fullscreen", "bounce_source", Depth::Off, HDR, 1),
            Gather => ("fullscreen", "gather", Depth::Off, HDR, 1),
            ReturnLight => ("fullscreen", "return_light", Depth::Off, HDR, 1),
            TerrainMirror => ("model", "shade_ground", Depth::Write, HDR, 1),
            PlantsMirror => ("model", "shade_plant", Depth::Write, HDR, 1),
            Reflection => ("model", "shade_prop", Depth::Write, HDR, 1),
            ReflectionSky => ("sky_vertex", "sky_colour", Depth::Read, HDR, 1),
            Terrain => ("model", "shade_ground", Depth::Write, HDR, MSAA),
            Plants => ("model", "shade_plant", Depth::Write, HDR, MSAA),
            Scene => ("model", "shade_prop", Depth::Write, HDR, MSAA),
            Sky => ("sky_vertex", "sky_colour", Depth::Read, HDR, MSAA),
            SimulateEffects => return None,
            Embers => ("sprite_vertex", "embers", Depth::Read, HDR, MSAA),
            SpriteColour => ("sprite_vertex", "sprite_colour", Depth::Read, HDR, MSAA),
            TrackProps => ("moving_model", "moving_prop", Depth::Write, HDR, MSAA),
            TrackPlants => ("moving_model", "moving_plant", Depth::Write, HDR, MSAA),
            TrackTerrain => ("model", "moving_ground", Depth::Write, HDR, MSAA),
            Accumulate => ("fullscreen", "accumulate", Depth::Off, HDR, 1),
            Scatter => ("fullscreen", "scatter", Depth::Off, HDR, 1),
            Finish => ("fullscreen", "develop", Depth::Off, output, 1),
            Film => ("fullscreen", "develop", Depth::Off, HDR, 1),
            Focus => ("fullscreen", "focus_lens", Depth::Off, output, 1),
        };
        Some(Draw {
            vertex,
            pixel: (self != SolidShadow).then_some(pixel),
            depth,
            color,
            samples,
            particles: matches!(self, Embers | SpriteColour),
            alpha_to_coverage: matches!(
                self,
                Scene | Terrain | Plants | TrackProps | TrackPlants | TrackTerrain
            ),
            motion: matches!(self, TrackProps | TrackPlants | TrackTerrain),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TileFilter {
    pub(super) anisotropy: u32,
    pub(super) mip_bias: f32,
}

impl TileFilter {
    pub(super) const fn unbiased(anisotropy: u32) -> Self {
        Self {
            anisotropy,
            mip_bias: 0.0,
        }
    }
}

#[derive(Clone)]
pub(super) struct Prepared {
    pass: Pass,
    draw: Option<Draw>,
    root: ID3D12RootSignature,
    bindings: Bindings,
}

impl Pipeline {
    pub(crate) fn new(
        device: &ID3D12Device,
        pass: Pass,
        output: DXGI_FORMAT,
        tile_anisotropy: u32,
    ) -> Result<Self> {
        Prepared::new(device, pass, output, TileFilter::unbiased(tile_anisotropy))?.build(
            device,
            false,
            &mut States::Library(&mut Cache::bypass("disabled")),
        )
    }
}

impl Prepared {
    pub(super) fn new(
        device: &ID3D12Device,
        pass: Pass,
        output: DXGI_FORMAT,
        tile: TileFilter,
    ) -> Result<Self> {
        ensure!(
            (1..=16).contains(&tile.anisotropy),
            "Invalid forest tile anisotropy"
        );
        ensure!(
            !matches!(pass, Pass::Finish | Pass::Focus) || output != DXGI_FORMAT_UNKNOWN,
            "Choose a presentation RTV format for {pass:?}"
        );
        let bindings = Bindings::for_pass(pass);
        let draw = pass.draw(output);
        let root = layout::create(
            device,
            &bindings,
            tile,
            draw.is_some_and(|draw| matches!(draw.vertex, "model" | "moving_model")),
        )
        .with_context(|| format!("{pass:?} root signature"))?;
        Ok(Self {
            pass,
            draw,
            root,
            bindings,
        })
    }

    pub(super) fn build(
        self,
        device: &ID3D12Device,
        split_particles: bool,
        cache: &mut States<'_>,
    ) -> Result<Pipeline> {
        let Self {
            pass,
            draw,
            root,
            bindings,
        } = self;
        let mut remaining_samples = None;
        let state = match draw {
            Some(draw) if pass == Pass::Embers && split_particles => {
                // Keep the same shader, depth test and per-sample blend order.
                // The two disjoint masks cover each of the four samples once.
                const {
                    assert!(MSAA == 4);
                }
                remaining_samples = Some(
                    graphics(device, &root, draw, 0b1100, cache)
                        .context("Second particle sample pair")?,
                );
                graphics(device, &root, draw, 0b0011, cache)
            }
            Some(draw) => graphics(device, &root, draw, u32::MAX, cache),
            None => simulate(device, &root, cache),
        }
        .with_context(|| format!("{pass:?} pipeline state"))?;
        Ok(Pipeline {
            root,
            state,
            remaining_samples,
            bindings,
        })
    }
}

fn bytecode(entry: &str) -> D3D12_SHADER_BYTECODE {
    let bytes = shader(entry);
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: bytes.as_ptr().cast(),
        BytecodeLength: bytes.len(),
    }
}

fn color_blend(draw: Draw) -> D3D12_BLEND_DESC {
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
    if draw.particles {
        targets[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: TRUE,
            DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
            DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
            RenderTargetWriteMask: (D3D12_COLOR_WRITE_ENABLE_RED.0
                | D3D12_COLOR_WRITE_ENABLE_GREEN.0
                | D3D12_COLOR_WRITE_ENABLE_BLUE.0) as u8,
            ..opaque
        };
    }
    D3D12_BLEND_DESC {
        AlphaToCoverageEnable: BOOL::from(draw.alpha_to_coverage),
        IndependentBlendEnable: FALSE,
        RenderTarget: targets,
    }
}

fn graphics(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    draw: Draw,
    sample_mask: u32,
    cache: &mut States<'_>,
) -> windows::core::Result<ID3D12PipelineState> {
    let stencil = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
        StencilPassOp: D3D12_STENCIL_OP_KEEP,
        StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
    };
    let input = model_input();
    let shadow = draw.depth == Depth::Shadow;
    let depth_enabled = draw.depth != Depth::Off;
    let mut rtv_formats = [DXGI_FORMAT_UNKNOWN; 8];
    rtv_formats[0] = draw.color;
    if draw.motion {
        rtv_formats[1] = DXGI_FORMAT_R16G16_FLOAT;
    }
    let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        VS: bytecode(draw.vertex),
        PS: draw.pixel.map(bytecode).unwrap_or_default(),
        BlendState: color_blend(draw),
        SampleMask: sample_mask,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            FrontCounterClockwise: TRUE,
            DepthBias: if shadow { 2 } else { 0 },
            DepthBiasClamp: 0.0,
            SlopeScaledDepthBias: if shadow { 1.7 } else { 0.0 },
            DepthClipEnable: TRUE,
            MultisampleEnable: BOOL::from(draw.samples > 1),
            AntialiasedLineEnable: FALSE,
            ForcedSampleCount: 0,
            ConservativeRaster: D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF,
        },
        DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: BOOL::from(depth_enabled),
            DepthWriteMask: if matches!(draw.depth, Depth::Write | Depth::Shadow) {
                D3D12_DEPTH_WRITE_MASK_ALL
            } else {
                D3D12_DEPTH_WRITE_MASK_ZERO
            },
            DepthFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
            StencilEnable: FALSE,
            StencilReadMask: u8::MAX,
            StencilWriteMask: u8::MAX,
            FrontFace: stencil,
            BackFace: stencil,
        },
        InputLayout: if matches!(draw.vertex, "model" | "moving_model") {
            D3D12_INPUT_LAYOUT_DESC {
                pInputElementDescs: input.as_ptr(),
                NumElements: input.len() as u32,
            }
        } else {
            D3D12_INPUT_LAYOUT_DESC::default()
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        NumRenderTargets: u32::from(draw.color != DXGI_FORMAT_UNKNOWN) + u32::from(draw.motion),
        RTVFormats: rtv_formats,
        DSVFormat: if depth_enabled {
            DEPTH
        } else {
            DXGI_FORMAT_UNKNOWN
        },
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: draw.samples,
            Quality: 0,
        },
        ..Default::default()
    };
    let state = cache.state(|entry| {
        // SAFETY: The root, inputs, bytecode and any library name remain valid
        // through both synchronous paths using the same descriptor.
        unsafe {
            match entry {
                Some((library, name)) => library.LoadGraphicsPipeline(name, &desc),
                None => device.CreateGraphicsPipelineState(&desc),
            }
        }
    });
    drop(ManuallyDrop::into_inner(desc.pRootSignature));
    state
}

fn simulate(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    cache: &mut States<'_>,
) -> windows::core::Result<ID3D12PipelineState> {
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        CS: bytecode("simulate_effects"),
        ..Default::default()
    };
    let state = cache.state(|entry| {
        // SAFETY: The root, bytecode and any library name remain valid
        // through both synchronous paths using the same descriptor.
        unsafe {
            match entry {
                Some((library, name)) => library.LoadComputePipeline(name, &desc),
                None => device.CreateComputePipelineState(&desc),
            }
        }
    });
    drop(ManuallyDrop::into_inner(desc.pRootSignature));
    state
}
