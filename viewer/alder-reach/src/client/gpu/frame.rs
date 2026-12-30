use crate::{
    lighting::Look,
    math::{Lens, V},
    mesh::Mesh,
};

pub use crate::mesh::Mode;

pub struct Frame<'a> {
    pub look: Look,
    pub lens: Lens,
    pub focus: V,
    pub seconds: f32,
    pub mode: Mode,
    pub moving: &'a Mesh,
    pub overlay: &'a [u8],
    pub(crate) settings: Option<&'a crate::player_services::Menu>,
}
