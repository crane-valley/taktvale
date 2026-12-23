use super::Gpu;
use crate::{mesh::Mesh, shell::DisplayDevice};
use anyhow::Result;
use std::sync::Arc;
use winit::window::Window;

impl DisplayDevice for Gpu {
    fn open(window: Arc<Window>, mesh: &Mesh) -> Result<Self> {
        pollster::block_on(Gpu::new(Some(window), mesh))
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        Gpu::resize(self, width, height);
        Ok(())
    }

    fn set_light(&mut self, light: u8) {
        Gpu::set_light(self, light);
    }

    fn cycle_light(&mut self, indirect: bool) -> String {
        Gpu::cycle_light(self, indirect)
    }

    fn cycle_levels(&mut self) -> String {
        Gpu::cycle_levels(self)
    }

    fn cycle_reflections(&mut self) -> String {
        Gpu::cycle_reflections(self)
    }

    fn cycle_post(&mut self) -> String {
        Gpu::cycle_post(self)
    }

    fn cycle_bounces(&mut self) -> String {
        Gpu::cycle_bounces(self)
    }
}
