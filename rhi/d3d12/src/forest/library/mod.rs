//! Fir Creek records names in the legacy pass order, including both particle masks.
#[cfg(test)]
mod tests;

use super::{FOREST_DXIL_KEY, Variant};
use crate::library::Recipe;
pub(super) use crate::library::{Cache, Report};
use windows::{
    Win32::Graphics::Direct3D12::{ID3D12PipelineLibrary as Library, ID3D12PipelineState as State},
    core::{PCWSTR, Result as WinResult},
};

// Cold jobs record every state as it is created, including both particle masks.
// Only the serial path can read a library or advance its name index.
pub(super) enum States<'a> {
    Library(&'a mut Cache),
    Record(&'a mut Vec<State>),
}

impl States<'_> {
    pub(super) fn state(
        &mut self,
        create: impl Fn(Option<(&Library, PCWSTR)>) -> WinResult<State>,
    ) -> WinResult<State> {
        match self {
            Self::Library(cache) => cache.state(create),
            Self::Record(states) => {
                let state = create(None)?;
                states.push(state.clone());
                Ok(state)
            }
        }
    }
}

impl From<Variant> for Recipe {
    fn from(variant: Variant) -> Self {
        Self {
            directory: "FirCreek",
            prefix: "forest",
            revision: b"Fir Creek PSO recipe 2",
            shaders: FOREST_DXIL_KEY,
            slot: u8::from(variant.full)
                | u8::from(variant.temporal) << 1
                | u8::from(variant.split_particles) << 2
                | u8::from(variant.format == crate::surface::OUTPUT) << 3,
            format: variant.format,
        }
    }
}
