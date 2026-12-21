use super::{Device, Format, Image, Pending, Pipeline, ShaderOutput, render_target};
use crate::{
    objects::{Heap, SAMPLED, Texture, viewport},
    resource::transition,
};
use anyhow::{Result, ensure};
use windows::Win32::{
    Foundation::RECT,
    Graphics::{Direct3D12::*, Dxgi::Common::*},
};

const GRADIENT_SIDE: u32 = 2048;
const GRADIENT_MIPS: u16 = 10;
const GRADIENT_COLUMNS: u32 = 256;
const GRADIENT_ROWS: u32 = 12;
const COVERAGE_WIDTH: u32 = 256;
const COVERAGE_HEIGHT: u32 = 1024;

impl Device {
    /// Return storage bytes from the shared 3,072-sample gradient sweep.
    pub fn gradients(&mut self, chain: &[u8]) -> Result<Vec<u8>> {
        let inner = &mut self.inner;
        let device = &inner.platform.device;
        let resources = &mut *inner.resources;
        let slot = inner.queue.start()?;
        let mut desc = Texture::image(DXGI_FORMAT_BC3_UNORM_SRGB, [GRADIENT_SIDE; 2]);
        desc.MipLevels = GRADIENT_MIPS;
        let atlas = Texture::sampled(device, slot, desc, chain)?;
        let heap = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1)?;
        atlas.srv(device, heap.cpu(0), true);
        let size = (GRADIENT_COLUMNS * GRADIENT_ROWS * 48) as usize;
        let output = ShaderOutput::new(device, size)?;
        output.dispatch(
            &slot.list,
            &resources.gradient,
            &heap,
            0,
            [GRADIENT_COLUMNS / 32, GRADIENT_ROWS, 1],
        );
        let (_, read) = self.complete(Pending {
            _heaps: vec![heap],
            _resources: vec![atlas.raw, output.gpu],
            texture_readback: None,
            shader_readback: Some((output.staging, size)),
        })?;
        Ok(read)
    }

    /// Capture the raw four-bit sample mask per pixel from the Full sprays atlas.
    pub fn coverage(&mut self, size: [u32; 2], mips: u16, atlas_chain: &[u8]) -> Result<Vec<u8>> {
        Image {
            format: Format::Bc3Srgb,
            width: size[0],
            height: size[1],
            mips: mips.into(),
            layers: &[atlas_chain],
        }
        .validate()?;
        ensure!(mips > 3, "Coverage requires atlas mip 3");
        let inner = &mut self.inner;
        let device = &inner.platform.device;
        let resources = &mut *inner.resources;
        let slot = inner.queue.start()?;
        let mut desc = Texture::image(DXGI_FORMAT_BC3_UNORM_SRGB, size);
        desc.MipLevels = mips;
        let atlas = Texture::sampled(device, slot, desc, atlas_chain)?;
        let [w, h] = [COVERAGE_WIDTH, COVERAGE_HEIGHT];
        let mut desc = Texture::image(DXGI_FORMAT_R16G16B16A16_FLOAT, [w, h]);
        desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        desc.SampleDesc.Count = 4;
        let surface = render_target(device, desc)?;
        let rtv_heap = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1)?;
        let views = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 2)?;
        atlas.srv(device, views.cpu(0), true);
        surface.srv(device, views.cpu(1), false);
        let list = &slot.list;
        viewport(list, [w, h]);
        let rtv = rtv_heap.cpu(0);
        // SAFETY: A default RTV describes the typed, four-sample surface.
        // The two PSOs match its format and sample count. Each full-screen
        // triangle is clipped to the same half as the wgpu coverage test.
        unsafe {
            device.CreateRenderTargetView(&surface.raw, None, rtv);
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.ClearRenderTargetView(rtv, &[0.; 4], None);
            list.SetDescriptorHeaps(&[Some(views.raw.clone())]);
            for (top, pipeline) in [(0, &resources.hardware), (h / 2, &resources.controlled)] {
                list.RSSetScissorRects(&[RECT {
                    left: 0,
                    top: top as i32,
                    right: w as i32,
                    bottom: (top + h / 2) as i32,
                }]);
                bind_atlas(list, pipeline, &views);
                list.DrawInstanced(3, 1, 0, 0);
            }
            list.OMSetRenderTargets(0, None, false, None);
        }
        transition(
            list,
            &surface.raw,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            SAMPLED,
        );
        let size = (w * h * 4) as usize;
        let output = ShaderOutput::new(device, size)?;
        output.dispatch(list, &resources.masks, &views, 1, [w / 8, h / 8, 1]);
        let (_, read) = self.complete(Pending {
            _heaps: vec![rtv_heap, views],
            _resources: vec![surface.raw, atlas.raw, output.gpu],
            texture_readback: None,
            shader_readback: Some((output.staging, size)),
        })?;
        Ok(read)
    }
}

/// # Safety
/// The descriptor heap must already be bound, and its first entry must be
/// the atlas array SRV described by the coverage root signature.
unsafe fn bind_atlas(list: &ID3D12GraphicsCommandList, pipeline: &Pipeline, views: &Heap) {
    // SAFETY: The caller supplies the live, bound heap and matching pipeline.
    unsafe {
        list.SetGraphicsRootSignature(&pipeline.root);
        list.SetPipelineState(&pipeline.state);
        list.SetGraphicsRootDescriptorTable(0, views.gpu(0));
    }
}
