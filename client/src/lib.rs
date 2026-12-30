//! Where a game starts: a window, one input for each frame and a device that
//! comes back after a loss. The crates below are here under their own names.

#[cfg(windows)]
mod client;
mod screen;

#[cfg(windows)]
pub use client::{Client, Frame, run};
pub use screen::{Failure, Open, Paced, Ready, Screen, Wait};

#[cfg(all(windows, feature = "d3d12"))]
pub use taktvale_d3d12 as d3d12;
pub use taktvale_frame as frame;
pub use taktvale_gpu as gpu;
pub use taktvale_kit as kit;
pub use taktvale_shell as shell;
#[cfg(feature = "vulkan")]
pub use taktvale_vulkan as vulkan;
#[cfg(windows)]
pub use taktvale_windows as windows;
