use crate::gpu::fault;
use ash::{khr, vk};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::CStr;
use taktvale_gpu::{Error, Result};

pub const NAME: Option<&CStr> = Some(khr::win32_surface::NAME);
pub const NAMES_OBJECTS: bool = true;
pub type Handle = raw_window_handle::Win32WindowHandle;
pub struct Calls(khr::win32_surface::Instance);

impl Calls {
    pub fn new(entry: &ash::Entry, instance: &ash::Instance) -> Self {
        Self(khr::win32_surface::Instance::new(entry, instance))
    }
    /// # Safety
    /// The device belongs to this instance and has the family.
    pub unsafe fn presents(&self, device: vk::PhysicalDevice, family: u32) -> bool {
        // SAFETY: As the caller promised.
        unsafe {
            self.0
                .get_physical_device_win32_presentation_support(device, family)
        }
    }
    /// # Safety
    /// The window lives as long as the surface.
    pub unsafe fn surface(&self, w: Handle) -> Result<vk::SurfaceKHR> {
        let info = vk::Win32SurfaceCreateInfoKHR::default()
            .hinstance(w.hinstance.map_or(0, |h| h.get()))
            .hwnd(w.hwnd.get());
        // SAFETY: As the caller promised.
        unsafe { self.0.create_win32_surface(&info, None) }.map_err(|e| fault("surface", e))
    }
}

pub fn handle(window: &dyn HasWindowHandle) -> Result<Handle> {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(w)) => Ok(w),
        _ => Err(Error::invalid("a surface needs a Win32 window")),
    }
}
