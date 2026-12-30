#[cfg(windows)]
mod build;
mod check;
#[cfg(windows)]
mod dxc;
pub mod spirv;

#[cfg(windows)]
pub use build::{Job, build, find};
pub use check::{Expected, Form, Found, Input, Interface, Passed, Wanted, What};
#[cfg(windows)]
pub use dxc::{Compiled, Compiler, Source};
pub use taktvale_gpu as gpu;
pub use taktvale_kit as kit;

#[cfg(all(test, windows))]
mod tests;
