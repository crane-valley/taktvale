#[cfg(target_os = "android")]
mod activity;
#[cfg(target_os = "android")]
mod log;
#[cfg(target_os = "android")]
mod ndk;
#[cfg(any(test, target_os = "android"))]
mod post;

#[cfg(target_os = "android")]
pub use {
    activity::{Shell, Window, create},
    log::{Level, log},
    ndk::ANativeActivity,
};
