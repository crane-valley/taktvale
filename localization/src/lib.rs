//! Compile game catalogs on the build host. The optional layout feature can
//! be used on its own by a player rendering the resulting text.
#[cfg(feature = "compiler")]
mod compiler;
#[cfg(feature = "compiler")]
mod pattern;
#[cfg(feature = "compiler")]
pub use compiler::*;
#[cfg(feature = "compiler")]
pub use pattern::{Argument, Field, GENDERS, Pattern, Preview, categories, parse};
#[cfg(feature = "compiler")]
include!("cardinal.rs");

#[cfg(feature = "layout")]
pub mod layout;

#[cfg(all(test, feature = "compiler"))]
mod tests;
