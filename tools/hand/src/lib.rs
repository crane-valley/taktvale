#[cfg(windows)]
mod desk;
#[cfg(target_os = "android")]
mod reader;

#[cfg(windows)]
pub use desk::*;
#[cfg(target_os = "android")]
pub use reader::Reader;
