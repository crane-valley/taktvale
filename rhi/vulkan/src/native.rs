#[cfg_attr(windows, path = "native/win32.rs")]
#[cfg_attr(target_os = "android", path = "native/android.rs")]
#[cfg_attr(not(any(windows, target_os = "android")), path = "native/none.rs")]
mod system;

pub use system::{Calls, Handle, NAME, NAMES_OBJECTS, handle};
