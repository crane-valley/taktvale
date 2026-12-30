//! Windows host services. Dedicated servers do not depend on this crate.

#[cfg(feature = "player")]
pub mod player;

#[cfg(all(windows, feature = "sound"))]
pub mod sound;

#[cfg(all(windows, feature = "window"))]
pub mod window;
