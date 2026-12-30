//! Windows player bindings for the existing village controller.
#[path = "../../presentation/src/actors.rs"]
pub mod actors;
pub mod camp;
mod controls;
pub(crate) use controls::Controls;
pub(crate) use winit::keyboard::KeyCode as Key;
pub mod gpu;
pub mod grove;
mod highlands;
pub mod hud;
pub mod landscape;
pub mod lighting;
pub mod mesh;
#[path = "../../presentation/src/particles.rs"]
pub mod particles;
#[path = "../../presentation/src/parts.rs"]
pub mod parts;
pub mod rig;
pub(crate) mod shell;
#[path = "../../presentation/src/wind.rs"]
pub mod wind;
pub mod stream {
    pub use crate::grove::Grade;
}
