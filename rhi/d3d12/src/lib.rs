//! Direct3D 12 for the rendering layers.
#![cfg(windows)]

mod barrier;
mod device;
mod format;
mod loader;
mod marks;
mod memory;
mod native;
mod pipeline;
mod platform;
mod record;
mod screen;
mod support;

pub use barrier::{layout, states};
pub use device::{Barriers, Config, Direct3d12, Identity, VideoMemory};
pub use loader::{Batch, Loader};
pub use native::{NativeBuffer, NativeTexture};
pub use platform::{Adapter, Options, Validation};
pub use record::{Commands, Compute, Copies, Finished, Raster, Recording};

use taktvale_gpu::Error;
use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_ERROR_DRIVER_INTERNAL_ERROR,
};

pub(crate) struct Shared<T>(pub T);
// SAFETY: Direct3D 12 allows calls to every interface from any thread. Command
// lists and allocators must not be used by two at once, and each of them is
// owned by one `Commands` or by the device.
unsafe impl<T> Send for Shared<T> {}
// SAFETY: As above.
unsafe impl<T> Sync for Shared<T> {}
impl<T: Clone> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

fn fault(place: &str, e: windows::core::Error) -> Error {
    let text = format!("{place}: {e}");
    match e.code() {
        DXGI_ERROR_DEVICE_REMOVED
        | DXGI_ERROR_DEVICE_HUNG
        | DXGI_ERROR_DEVICE_RESET
        | DXGI_ERROR_DRIVER_INTERNAL_ERROR => Error::Lost(text),
        E_OUTOFMEMORY => Error::OutOfMemory(text),
        _ => Error::Invalid(text),
    }
}
