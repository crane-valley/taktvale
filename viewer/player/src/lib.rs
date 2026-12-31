#![cfg(all(windows, target_arch = "x86_64"))]

pub mod desk;
pub mod gpu;
pub mod grove;
mod highlands;
pub mod hud;
pub mod look;
pub mod menu;
pub mod phrase;
pub mod play;

pub use highlands::{horizon, mountains};
pub use taktvale_client::shell::Key;
pub(crate) use taktvale_view::{math, mesh, rig, wind};
