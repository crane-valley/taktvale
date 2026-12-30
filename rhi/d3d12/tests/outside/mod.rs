use std::{mem::ManuallyDrop, path::Path};
use taktvale_conformance::{Draws, Foreign, Things};
use taktvale_d3d12::{self as d3d12, Direct3d12};
use taktvale_gpu::{Beyond, Commands, CommandsOf, Device, Error, Result};
use taktvale_shaders::{Compiler, Form};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct3D12::*, Dxgi::Common::*},
    },
    core::Interface,
};

const FILE: &str = "../../tools/conformance/hlsl/outside.hlsl";

pub struct Own {
    root: ID3D12RootSignature,
    fill: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
    resources: [ID3D12Resource; 2],
    mesh: Option<(ID3D12RootSignature, ID3D12PipelineState)>,
}

fn fault(e: windows::core::Error) -> Error {
    Error::invalid(e.to_string())
}

#[repr(C, align(8))]
struct Part<T> {
    kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE,
    value: T,
}
#[repr(C)]
struct Stream {
    root: Part<ManuallyDrop<Option<ID3D12RootSignature>>>,
    mesh: Part<D3D12_SHADER_BYTECODE>,
    pixel: Part<D3D12_SHADER_BYTECODE>,
    raster: Part<D3D12_RASTERIZER_DESC>,
    depth: Part<D3D12_DEPTH_STENCIL_DESC>,
    targets: Part<D3D12_RT_FORMAT_ARRAY>,
}

fn code(bytes: &[u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: bytes.as_ptr().cast(),
        BytecodeLength: bytes.len(),
    }
}
fn borrowed<T: Interface>(it: &T) -> ManuallyDrop<Option<T>> {
    // SAFETY: One interface pointer that is never released through this copy.
    unsafe { std::mem::transmute_copy(it) }
}

fn mesh(
    device: &ID3D12Device,
    [mesh, pixel]: [&[u8]; 2],
) -> windows::core::Result<(ID3D12RootSignature, ID3D12PipelineState)> {
    let mut targets = D3D12_RT_FORMAT_ARRAY {
        NumRenderTargets: 1,
        ..Default::default()
    };
    targets.RTFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    // SAFETY: The code holds its root signature, and the stream outlives the
    // call that reads it.
    unsafe {
        let root: ID3D12RootSignature = device.CreateRootSignature(0, mesh)?;
        let mut stream = Stream {
            root: Part {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE,
                value: borrowed(&root),
            },
            mesh: Part {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS,
                value: code(mesh),
            },
            pixel: Part {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS,
                value: code(pixel),
            },
            raster: Part {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER,
                value: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
            },
            depth: Part {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL,
                value: D3D12_DEPTH_STENCIL_DESC::default(),
            },
            targets: Part {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS,
                value: targets,
            },
        };
        let desc = D3D12_PIPELINE_STATE_STREAM_DESC {
            SizeInBytes: size_of::<Stream>(),
            pPipelineStateSubobjectStream: (&raw mut stream).cast(),
        };
        let made = device.cast::<ID3D12Device2>()?.CreatePipelineState(&desc)?;
        Ok((root, made))
    }
}

fn make(d: &Direct3d12, things: &Things, shaders: [&[u8]; 3]) -> Result<Own> {
    let (device, words) = (d.device(), d.buffer(things.words)?);
    let picture = d.texture(things.picture)?;
    let [fill, meshes, green] = shaders;
    let can = d.support().beyond.contains(Beyond::MESH_SHADING);
    // SAFETY: Every description outlives its call, and both places are inside
    // of the heap.
    let made = unsafe {
        let make = || {
            let root: ID3D12RootSignature = device.CreateRootSignature(0, fill)?;
            let state = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: borrowed(&root),
                CS: code(fill),
                ..Default::default()
            };
            let state = device.CreateComputePipelineState(&state)?;
            let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
            let heap: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: 2,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })?;
            let mut at = heap.GetCPUDescriptorHandleForHeapStart();
            let none = None::<&ID3D12Resource>;
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV {
                        FirstElement: words.offset / 4,
                        NumElements: words.size as u32 / 4,
                        StructureByteStride: 4,
                        ..Default::default()
                    },
                },
                ..Default::default()
            };
            device.CreateUnorderedAccessView(words.resource, none, Some(&view), at);
            at.ptr += device.GetDescriptorHandleIncrementSize(kind) as usize;
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: picture.target,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            device.CreateUnorderedAccessView(picture.resource, none, Some(&view), at);
            let mesh = can.then(|| mesh(device, [meshes, green])).transpose()?;
            Ok(Own {
                root,
                fill: state,
                heap,
                resources: [words.resource.clone(), picture.resource.clone()],
                mesh,
            })
        };
        make()
    };
    made.map_err(fault)
}

impl Own {
    fn change(
        &self,
        list: &ID3D12GraphicsCommandList4,
        from: D3D12_RESOURCE_STATES,
        to: D3D12_RESOURCE_STATES,
    ) {
        let all = self.resources.each_ref().map(|r| D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: borrowed(r),
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: from,
                    StateAfter: to,
                }),
            },
        });
        // SAFETY: The resources outlive the submission.
        unsafe { list.ResourceBarrier(&all) }
    }
}

impl Foreign<Direct3d12> for Own {
    fn new(d: &Direct3d12, things: &Things) -> Result<Self> {
        let dxc =
            std::env::var_os("TAKTVALE_SHADERS_DXC").expect("TAKTVALE_SHADERS_DXC names dxc.exe");
        let compiler = Compiler::beside(Path::new(&dxc)).map_err(Error::invalid)?;
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
        let code = |entry, target| {
            let made = compiler.plain(&file, entry, target, Form::Dxil, "");
            made.map_err(Error::invalid)
        };
        let shaders = [
            code("fill", "cs_6_0")?,
            code("mesh", "ms_6_5")?,
            code("green", "ps_6_0")?,
        ];
        make(d, things, shaders.each_ref().map(|s| &s[..]))
    }
    fn meshes(&self) -> bool {
        self.mesh.is_some()
    }
    fn fill<'a: 'r, 'r>(&self, c: &mut CommandsOf<'a, 'r, Direct3d12>, handed: bool)
    where
        d3d12::Recording<'a>: 'r,
    {
        let (common, open) = (
            d3d12::states(taktvale_gpu::Access::EXTERNAL),
            d3d12::states(taktvale_gpu::Access::STORAGE_WRITE),
        );
        c.native("fill", Some(3), |_, list| {
            if handed {
                self.change(list, common, open)
            }
            // SAFETY: The heap, the signature and the pipeline outlive the
            // submission, which the case waits for.
            unsafe {
                list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
                list.SetComputeRootSignature(&self.root);
                list.SetPipelineState(&self.fill);
                let start = self.heap.GetGPUDescriptorHandleForHeapStart();
                list.SetComputeRootDescriptorTable(0, start);
                list.Dispatch(8, 8, 1)
            }
            if handed {
                self.change(list, open, common)
            }
            Ok(())
        })
    }
    fn draw<'a: 'r, 'r>(
        &self,
        r: &mut <CommandsOf<'a, 'r, Direct3d12> as Commands>::Raster,
        draws: Draws,
    ) where
        d3d12::Recording<'a>: 'r,
    {
        r.native(|_, list| {
            // SAFETY: As above. The structures are copied by the list.
            unsafe {
                list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
                list.RSSetViewports(&[D3D12_VIEWPORT {
                    Width: 64.,
                    Height: 64.,
                    MaxDepth: 1.,
                    ..Default::default()
                }]);
                list.RSSetScissorRects(&[RECT {
                    left: 0,
                    top: 0,
                    right: 16,
                    bottom: 64,
                }]);
                if let (Draws::Mesh, Some((root, state))) = (draws, &self.mesh) {
                    list.SetGraphicsRootSignature(root);
                    list.SetPipelineState(state);
                    let list: ID3D12GraphicsCommandList6 = list.cast().map_err(fault)?;
                    list.DispatchMesh(1, 1, 1)
                }
            }
            Ok(())
        })
    }
}
