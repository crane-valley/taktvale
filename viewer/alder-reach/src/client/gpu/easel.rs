use super::{Frame, Gpu, adapter, api::Format, options};
use crate::{lighting::Look, mesh::Mesh};
use anyhow::{Result, anyhow, ensure};
use serde_json::Value;
use taktvale_client::{Failure, d3d12::gpu::Direct3d12, gpu::Surface};

pub struct Easel {
    device: Direct3d12,
    surface: Surface,
    gpu: Gpu,
}

impl Easel {
    pub fn new(land: &Mesh, size: [u32; 2], look: Look) -> Result<Self> {
        let open = || -> Result<_, Failure> {
            let mut device = Direct3d12::open(options(look))?;
            let surface = device.create_offscreen(Format::Rgba8Srgb, size)?;
            let gpu = Gpu::new(&mut device, surface, land, look)?;
            Ok(Self {
                device,
                surface,
                gpu,
            })
        };
        open().map_err(|e| anyhow!(e))
    }
    pub fn pixels(&mut self, frame: &Frame) -> Result<Vec<u8>> {
        let drawn = self.gpu.draw(&mut self.device, self.surface, frame);
        drawn.map_err(|e| anyhow!(e))?;
        Ok(self.device.shown(self.surface)?)
    }
    pub fn adapter(&self) -> Result<Value> {
        adapter(&self.device)
    }
    pub fn geometry(&self) -> Value {
        self.gpu.geometry()
    }
    pub fn finish(self) -> Result<()> {
        let count = self.device.messages()?;
        ensure!(count == 0, "D3D12 reported {count} warnings");
        Ok(())
    }
}
