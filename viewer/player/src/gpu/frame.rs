use super::Page;
use crate::{
    look::Look,
    math::{Lens, V},
    menu::Menu,
    mesh::Mesh,
};
use std::sync::Arc;

pub use crate::mesh::Mode;

pub struct Frame<'a> {
    pub look: Look,
    pub lens: Lens,
    pub focus: V,
    pub cutaway: f32,
    pub seconds: f32,
    pub mode: Mode,
    pub pages: &'a [Arc<Page>],
    pub moving: &'a Mesh,
    pub overlay: &'a [u8],
    pub menu: Option<&'a Menu>,
}
