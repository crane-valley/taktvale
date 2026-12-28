use super::device::Direct3d12;
use taktvale_gpu::{Buffer, Result, Surface, Texture};
use windows::Win32::Graphics::{
    Direct3D12::{ID3D12CommandQueue, ID3D12Device, ID3D12Resource},
    Dxgi::{Common::DXGI_FORMAT, IDXGIAdapter4, IDXGISwapChain3},
};

#[derive(Clone, Copy)]
pub struct NativeTexture<'a> {
    pub resource: &'a ID3D12Resource,
    /// What the resource, a view that reads it and a view that writes it have.
    pub memory: DXGI_FORMAT,
    pub sampled: DXGI_FORMAT,
    pub target: DXGI_FORMAT,
}

#[derive(Clone, Copy)]
pub struct NativeBuffer<'a> {
    pub resource: &'a ID3D12Resource,
    pub offset: u64,
    pub size: u64,
}

impl Direct3d12 {
    pub fn device(&self) -> &ID3D12Device {
        &self.core.device.0
    }
    pub fn adapter(&self) -> &IDXGIAdapter4 {
        &self.core.platform.0.adapter
    }
    pub fn queue(&self) -> &ID3D12CommandQueue {
        &self.queue.0
    }
    pub fn texture(&self, texture: Texture) -> Result<NativeTexture<'_>> {
        let t = self.textures.get(texture)?;
        Ok(NativeTexture {
            resource: &t.resource.0,
            memory: t.formats.memory,
            sampled: t.formats.sampled,
            target: t.formats.target,
        })
    }
    pub fn buffer(&self, buffer: Buffer) -> Result<NativeBuffer<'_>> {
        let b = self.buffers.get(buffer)?;
        Ok(NativeBuffer {
            resource: &b.resource.0,
            offset: 0,
            size: b.size,
        })
    }
    /// `None` for a surface without a window.
    pub fn swap_chain(&self, surface: Surface) -> Result<Option<&IDXGISwapChain3>> {
        Ok(self.screens.get(surface)?.raw())
    }
}
