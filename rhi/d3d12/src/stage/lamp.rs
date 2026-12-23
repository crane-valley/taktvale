//! One local light, with a separate depth view per cube face.
use super::{Heap, Lighting, Texture, draw, objects, transition};
use anyhow::Result;
use std::cell::Cell;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

pub(super) struct Lamp {
    depth: Texture,
    cached: Texture,
    pose: Cell<Option<[f32; 4]>>,
    pub updates: Cell<u64>,
    pub copies: Cell<u64>,
    dsv: Heap,
    pub side: u32,
}

pub(super) fn bind(
    device: &ID3D12Device,
    target: D3D12_CPU_DESCRIPTOR_HANDLE,
    lamp: Option<&Lamp>,
) {
    let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_R32_FLOAT,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURECUBE,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            TextureCube: D3D12_TEXCUBE_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
                ResourceMinLODClamp: 0.0,
            },
        },
    };
    // SAFETY: The map has six square R32_TYPELESS slices and one mip.
    // A null resource makes a typed fallback for frames with no local light.
    unsafe {
        device.CreateShaderResourceView(lamp.map(|l| &l.depth.raw), Some(&view), target);
    }
}

impl Lamp {
    pub fn new(device: &ID3D12Device, side: u32) -> Result<Self> {
        let depth = Texture::depth(device, [side; 2], 6, 1)?;
        let dsv = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 6)?;
        for face in 0..6 {
            depth.dsv(device, dsv.cpu(face), face, false);
        }
        let cached = Texture::depth(device, [side; 2], 6, 1)?;
        Ok(Self {
            depth,
            dsv,
            side,
            cached,
            pose: Cell::default(),
            updates: Cell::default(),
            copies: Cell::default(),
        })
    }
    fn transfer(&self, list: &ID3D12GraphicsCommandList, save: bool) {
        let (from, to) = if save {
            (&self.depth, &self.cached)
        } else {
            (&self.cached, &self.depth)
        };
        transition(
            list,
            &from.raw,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        transition(
            list,
            &to.raw,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        // SAFETY: Both resources are retained six-slice maps with identical
        // formats, extents, flags and sample counts. Copy all faces together.
        unsafe {
            list.CopyResource(&to.raw, &from.raw);
        }
        transition(
            list,
            &to.raw,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
        );
        transition(
            list,
            &from.raw,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
        );
    }

    fn faces<const N: usize>(
        &self,
        list: &ID3D12GraphicsCommandList,
        meshes: [Option<&D3D12_VERTEX_BUFFER_VIEW>; N],
        clear: bool,
    ) {
        for face in 0..6 {
            let depth = self.dsv.cpu(face);
            // SAFETY: Each DSV selects one writable slice. The matching
            // projection index goes into the single vertex constant at b1.
            unsafe {
                list.SetGraphicsRoot32BitConstant(3, face, 0);
                list.OMSetRenderTargets(0, None, false, Some(&depth));
                if clear {
                    list.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH, 1., 0, &[]);
                }
            }
            for view in meshes.into_iter().flatten() {
                draw(list, view);
            }
        }
    }

    pub fn invalidate(&self) {
        self.pose.set(None);
    }

    pub fn render(
        &self,
        list: &ID3D12GraphicsCommandList,
        pso: &ID3D12PipelineState,
        light: &Lighting,
        static_layers: [Option<&D3D12_VERTEX_BUFFER_VIEW>; 3],
        actors: [Option<&D3D12_VERTEX_BUFFER_VIEW>; 2],
    ) {
        objects::viewport(list, [self.side; 2]);
        // SAFETY: The lamp PSO is depth-only and shares the stage root.
        unsafe {
            list.SetPipelineState(pso);
        }
        let cached = static_layers.iter().any(Option::is_some);
        if cached {
            // The resident layers and the cube projection have no camera,
            // time or brightness dependence. One direct queue orders all
            // copies. The stage cannot record again after a failed submit.
            let [x, y, z] = light.lamp;
            let pose = [x, y, z, light.lamp_radius];
            if self.pose.get() == Some(pose) {
                self.transfer(list, false);
                self.copies.set(self.copies.get() + 1);
            } else {
                self.faces(list, static_layers, true);
                self.transfer(list, true);
                self.pose.set(Some(pose));
                self.updates.set(self.updates.get() + 1);
            }
        }
        if actors.iter().any(Option::is_some) || !cached {
            self.faces(list, actors, !cached);
        }
        transition(
            list,
            &self.depth.raw,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        );
    }
    pub fn finish(&self, list: &ID3D12GraphicsCommandList) {
        transition(
            list,
            &self.depth.raw,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
        );
    }
}
