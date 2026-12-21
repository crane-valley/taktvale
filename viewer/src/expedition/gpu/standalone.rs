#[allow(
    dead_code,
    reason = "Shared frame inputs include other camera modes and overlays"
)]
mod frame;
pub(crate) mod timing;
pub(crate) mod woodland;

pub use frame::{Frame, Mode, distribution};
