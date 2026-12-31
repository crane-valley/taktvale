mod album;
pub use album::{compare_frames, manifest, modes};
mod shared;
#[cfg(alder_display)]
pub(crate) use shared::digest;
pub use shared::{close, png_at};
pub(crate) use shared::{errors, read_pixels};

pub const W: u32 = 1280;
pub const H: u32 = 720;
