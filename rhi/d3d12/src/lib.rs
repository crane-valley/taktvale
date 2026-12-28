//! Windows platform boundary for Taktvale's direct command queue.
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(windows)]
mod capabilities;
#[cfg(windows)]
pub use capabilities::node_zero_memory;
#[cfg(all(windows, feature = "compat-probe"))]
pub mod compat_probe;
#[cfg(all(windows, feature = "forest"))]
pub mod forest;
#[cfg(all(windows, feature = "gpu"))]
pub mod gpu;
#[cfg(all(windows, any(feature = "forest", feature = "stage")))]
mod library;
#[cfg(all(
    windows,
    any(feature = "forest", feature = "compat-probe", feature = "stage")
))]
#[path = "forest/objects.rs"]
mod objects;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod queue;
#[cfg(windows)]
mod resource;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod timestamps;
#[cfg(windows)]
mod transfer;
#[cfg(windows)]
pub use runtime::Runtime;
#[cfg(all(windows, feature = "stage"))]
pub mod stage;
#[cfg(all(windows, any(feature = "forest", feature = "stage")))]
mod startup;
#[cfg(all(windows, any(feature = "forest", feature = "stage")))]
pub use startup::startup_parallelism;
#[cfg(windows)]
mod surface;
#[cfg(windows)]
pub use surface::{Presentation, Presenter};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Adapter {
    #[default]
    Hardware,
    Warp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Validation {
    #[default]
    Off,
    Debug,
    Gpu,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub adapter: Adapter,
    pub validation: Validation,
}

/// The number of command allocators and sets of frame-local resources.
pub const IN_FLIGHT: usize = 3;
