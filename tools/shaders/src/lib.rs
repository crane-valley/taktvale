mod check;
#[cfg(windows)]
mod dxc;
pub mod spirv;

pub use check::{Expected, Form, Found, Input, Interface, Passed, Wanted, What};
#[cfg(windows)]
pub use dxc::{Compiled, Compiler, Source};

#[cfg(all(test, windows))]
mod tests;
