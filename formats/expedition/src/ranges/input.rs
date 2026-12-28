use super::{Kind, Span};
use crate::{Result, record::Reader};
use std::io::{Read, Seek};
use taktvale_action::{
    camp::{self, store::session},
    frontier::{Commands, crew::Turn},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Turn(Commands),
    Operation(camp::Input),
}

#[derive(Clone, Copy)]
pub struct Page {
    pub(super) span: Span,
    pub(super) first: u32,
    pub(super) count: u32,
    pub(super) kind: Kind,
}

impl Page {
    pub fn span(&self) -> Span {
        self.span
    }
    pub fn first(&self) -> u32 {
        self.first
    }
    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn view<'a>(&self, product: &'a [u8]) -> Result<Inputs<'a>> {
        self.bind(self.span.view(product)?)
    }

    pub fn read<'a>(
        &self,
        source: &mut (impl Read + Seek),
        scratch: &'a mut [u8],
    ) -> Result<Inputs<'a>> {
        self.bind(self.span.read(source, scratch)?)
    }

    fn bind<'a>(&self, bytes: &'a [u8]) -> Result<Inputs<'a>> {
        if self.kind == Kind::Runs && run_count(bytes)? != self.count {
            return Err("page_count");
        }
        Ok(Inputs { page: *self, bytes })
    }
}

pub(super) fn run_count(bytes: &[u8]) -> Result<u32> {
    let mut r = Reader(bytes);
    let mut last = None;
    let mut total = 0u32;
    while !r.0.is_empty() {
        let packed = r.array::<3>()?;
        let n = r.word()?;
        if n == 0 || last == Some(packed) {
            return Err("page_run");
        }
        last = Some(packed);
        total = total.checked_add(u32::from(n)).ok_or("page_count")?;
    }
    Ok(total)
}

fn turn([a, b, c]: [u8; 3]) -> Result<Input> {
    let turn = Turn::decode([a, b, c, 0]).map_err(|_| "invalid_turn")?;
    Ok(Input::Turn(turn.commands))
}

/// The exact page remains borrowed. Decode only the requested operation.
pub struct Inputs<'a> {
    page: Page,
    bytes: &'a [u8],
}

impl Inputs<'_> {
    /// Positions are absolute and zero-based, including inside a run.
    pub fn get(&self, position: u32) -> Result<Input> {
        let mut local = position
            .checked_sub(self.page.first)
            .filter(|&n| n < self.page.count)
            .ok_or("input_position")?;
        if self.page.kind == Kind::Runs {
            let mut r = Reader(self.bytes);
            while !r.0.is_empty() {
                let packed = r.array()?;
                let n = u32::from(r.word()?);
                if local < n {
                    return turn(packed);
                }
                local -= n;
            }
            return Err("page_count");
        }
        let stride = self.page.kind.stride()?;
        let mut r = Reader(self.bytes);
        r.take((local as usize).checked_mul(stride).ok_or("page_count")?)?;
        if self.page.kind == Kind::Plan {
            let op = session::decode_input(r.take(stride)?).map_err(|_| "invalid_operation")?;
            Ok(Input::Operation(op))
        } else {
            turn(r.array()?)
        }
    }
}
