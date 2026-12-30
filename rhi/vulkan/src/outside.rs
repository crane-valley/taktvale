use crate::{device::Vulkan, format::format, gpu::lock, pass::Key};
use ash::vk;
use taktvale_gpu::{Buffer, Outputs, Result, Surface, Texture};

#[derive(Clone, Copy)]
pub struct NativeImage {
    pub image: vk::Image,
    pub format: vk::Format,
}

#[derive(Clone, Copy)]
pub struct NativeBuffer {
    pub buffer: vk::Buffer,
    pub offset: u64,
    pub size: u64,
}

impl Vulkan {
    pub fn instance(&self) -> &ash::Instance {
        &self.gpu.instance.raw
    }
    pub fn physical_device(&self) -> vk::PhysicalDevice {
        self.gpu.physical
    }
    pub fn device(&self) -> &ash::Device {
        &self.gpu.device
    }
    pub fn family(&self) -> u32 {
        self.gpu.draws.family
    }
    pub fn queue<T>(&self, calls: impl FnOnce(vk::Queue) -> T) -> T {
        let _turn = lock(&self.gpu.draws.turn);
        calls(self.gpu.draws.raw)
    }
    pub fn image(&self, texture: Texture) -> Result<NativeImage> {
        let t = self.textures.get(texture)?;
        Ok(NativeImage {
            image: t.image.raw,
            format: format(t.desc.format),
        })
    }
    pub fn buffer(&self, buffer: Buffer) -> Result<NativeBuffer> {
        let b = self.buffers.get(buffer)?;
        Ok(NativeBuffer {
            buffer: b.raw,
            offset: 0,
            size: b.size,
        })
    }
    pub fn render_pass(&self, outputs: &Outputs) -> Result<vk::RenderPass> {
        self.gpu.pass(&Key::of(outputs))
    }
    pub fn swap_chain(&self, surface: Surface) -> Result<Option<vk::SwapchainKHR>> {
        Ok(self.screens.get(surface)?.raw())
    }
}
