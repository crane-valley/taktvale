//! Compile game catalogs on the build host. The optional layout feature can
//! be used on its own by a player rendering the resulting text.
#[cfg(feature = "compiler")]
mod compiler;
#[cfg(feature = "compiler")]
mod pattern;
#[cfg(feature = "compiler")]
mod pseudo;
#[cfg(feature = "compiler")]
mod remarks;
#[cfg(feature = "compiler")]
pub use compiler::*;
#[cfg(feature = "compiler")]
pub use pattern::{
    Argument, Field, GENDERS, Pattern, Preview, categories, ordinal_categories, parse,
};
#[cfg(feature = "compiler")]
pub use remarks::remarks;
#[cfg(feature = "compiler")]
include!("cardinal.rs");
#[cfg(feature = "compiler")]
include!("decimal.rs");
#[cfg(feature = "compiler")]
include!("ordinal.rs");

#[cfg(feature = "layout")]
pub mod layout;

#[cfg(any(feature = "compiler", feature = "layout"))]
fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}' | '\u{2060}')
}

#[cfg(all(test, feature = "compiler"))]
mod tests;
