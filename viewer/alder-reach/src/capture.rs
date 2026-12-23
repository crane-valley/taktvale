#[path = "../../src/expedition/capture/album.rs"]
mod album;
pub use album::{compare_frames, manifest, modes};
#[path = "../../src/expedition/capture/shared.rs"]
mod shared;
pub use shared::{close, png_at};
pub(crate) use shared::{errors, read_pixels};
