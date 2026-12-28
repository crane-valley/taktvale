use crate::{Fault, Result};
use std::collections::HashMap;
use taktvale_gpu::{Access, Buffer, Texture, TextureDesc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct State {
    pub access: Access,
    pub defined: bool,
    pub written: bool,
}

impl State {
    pub const NEW: Self = Self {
        access: Access::NONE,
        defined: false,
        written: false,
    };
}

#[derive(Default)]
pub struct Ledger {
    textures: HashMap<Texture, Vec<State>>,
    buffers: HashMap<Buffer, State>,
}

impl Ledger {
    pub fn add_texture(&mut self, texture: Texture, desc: &TextureDesc) {
        self.textures.insert(
            texture,
            vec![State::NEW; (desc.mips * desc.layers) as usize],
        );
    }
    pub fn add_buffer(&mut self, buffer: Buffer) {
        self.buffers.insert(buffer, State::NEW);
    }
    pub fn adopt_texture(&mut self, texture: Texture, desc: &TextureDesc, access: Access) {
        let state = State {
            access,
            defined: true,
            written: false,
        };
        self.textures
            .insert(texture, vec![state; (desc.mips * desc.layers) as usize]);
    }
    pub fn adopt_buffer(&mut self, buffer: Buffer, access: Access) {
        self.buffers.insert(
            buffer,
            State {
                access,
                defined: true,
                written: false,
            },
        );
    }
    pub fn forget_texture(&mut self, texture: Texture) {
        self.textures.remove(&texture);
    }
    pub fn forget_buffer(&mut self, buffer: Buffer) {
        self.buffers.remove(&buffer);
    }
    pub(crate) fn texture(&self, texture: Texture) -> Result<&[State]> {
        self.textures
            .get(&texture)
            .map(|k| &k[..])
            .ok_or_else(|| unknown(texture))
    }
    pub(crate) fn buffer(&self, buffer: Buffer) -> Result<State> {
        self.buffers
            .get(&buffer)
            .copied()
            .ok_or_else(|| unknown(buffer))
    }
    pub(crate) fn set_texture(&mut self, texture: Texture, parts: &[State]) {
        if let Some(known) = self.textures.get_mut(&texture) {
            known.copy_from_slice(parts)
        }
    }
    pub(crate) fn set_buffer(&mut self, buffer: Buffer, state: State) {
        self.buffers.insert(buffer, state);
    }
}

fn unknown(what: impl std::fmt::Debug) -> Fault {
    Fault::Misuse(format!("the ledger does not know {what:?}"))
}
