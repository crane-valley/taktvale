use ash::vk;
use raw_window_handle::HasWindowHandle;
use std::ffi::CStr;
use taktvale_gpu::{Error, Result};

pub const NAME: Option<&CStr> = None;
pub const NAMES_OBJECTS: bool = true;
#[derive(Clone, Copy)]
pub enum Handle {}
pub struct Calls;

impl Calls {
    pub fn new(_: &ash::Entry, _: &ash::Instance) -> Self {
        Self
    }
    pub unsafe fn presents(&self, _: vk::PhysicalDevice, _: u32) -> bool {
        false
    }
    pub unsafe fn surface(&self, handle: Handle) -> Result<vk::SurfaceKHR> {
        match handle {}
    }
}

pub fn handle(_: &dyn HasWindowHandle) -> Result<Handle> {
    Err(Error::unsupported("a window: not on this system"))
}
