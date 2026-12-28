use crate::gpu::fault;
use ash::{khr, vk};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
};
use taktvale_gpu::{Error, Result};

pub const NAME: Option<&CStr> = Some(khr::android_surface::NAME);
/// The driver of the emulator (image BE2A.250530.026.F3) crashes in
/// vkSetDebugUtilsObjectNameEXT with every kind of object.
pub const NAMES_OBJECTS: bool = false;

#[derive(Clone, Copy)]
pub struct Handle(NonNull<c_void>);
// SAFETY: Any thread may use an ANativeWindow. Here it is only a value until
// `Calls::surface`.
unsafe impl Send for Handle {}
// SAFETY: As above.
unsafe impl Sync for Handle {}

pub struct Calls(khr::android_surface::Instance);

impl Calls {
    pub fn new(entry: &ash::Entry, instance: &ash::Instance) -> Self {
        Self(khr::android_surface::Instance::new(entry, instance))
    }
    /// The specification promises it for every family of every device.
    ///
    /// # Safety
    /// None is needed here.
    pub unsafe fn presents(&self, _: vk::PhysicalDevice, _: u32) -> bool {
        true
    }
    /// # Safety
    /// The window lives as long as the surface.
    pub unsafe fn surface(&self, w: Handle) -> Result<vk::SurfaceKHR> {
        let info = vk::AndroidSurfaceCreateInfoKHR::default().window(w.0.as_ptr().cast());
        // SAFETY: As the caller promised.
        unsafe { self.0.create_android_surface(&info, None) }.map_err(|e| fault("surface", e))
    }
}

pub fn handle(window: &dyn HasWindowHandle) -> Result<Handle> {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::AndroidNdk(w)) => Ok(Handle(w.a_native_window)),
        _ => Err(Error::invalid("a surface needs an ANativeWindow")),
    }
}
