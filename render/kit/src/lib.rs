pub mod bloom;
pub mod content;
pub mod draws;
pub mod instances;
pub mod layout;
pub mod mesh;
pub mod mips;
pub mod shadow;
pub mod temporal;
pub mod turn;
pub mod view;

pub const SHADERS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/hlsl");

#[cfg(test)]
mod tests;
