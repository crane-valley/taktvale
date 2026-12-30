use crate::view::{Rows, project};
use taktvale_frame::{Clear, Graph, Image, PassId, Result};
use taktvale_gpu::*;

pub struct Directional {
    pub still: Texture,
    pub live: Texture,
    still_desc: TextureDesc<'static>,
    live_desc: TextureDesc<'static>,
}

#[derive(Clone, Copy, Debug)]
pub struct DirectionalPasses {
    pub whole: PassId,
    /// Draws a part of `still` over again. Optional. Its first draw has to
    /// wipe the part, because no API clears a part of an attachment while it
    /// keeps the rest.
    pub patch: PassId,
    pub live: PassId,
    pub maps: [Image; 2],
}

fn map(name: &'static str, side: u32, layers: u32) -> TextureDesc<'static> {
    let uses = TextureUse::DEPTH | TextureUse::SAMPLED;
    TextureDesc {
        layers,
        ..TextureDesc::flat(name, Format::D16Unorm, [side; 2], uses)
    }
}

impl Directional {
    pub fn new(device: &mut impl Device, side: u32, format: Format) -> Result<Self> {
        let side = side.min(device.support().limits.texture_side);
        let still_desc = TextureDesc {
            format,
            ..map("still shadow", side, 1)
        };
        let live_desc = TextureDesc {
            format,
            ..map("live shadow", side / 2, 1)
        };
        let (still, live) = (
            device.create_texture(&still_desc)?,
            device.create_texture(&live_desc)?,
        );
        Ok(Self {
            still,
            live,
            still_desc,
            live_desc,
        })
    }
    pub fn side(&self) -> u32 {
        self.still_desc.size[0]
    }
    pub fn known(&self, ledger: &mut taktvale_frame::Ledger) {
        ledger.add_texture(self.still, &self.still_desc);
        ledger.add_texture(self.live, &self.live_desc)
    }
    pub fn declare(&self, g: &mut Graph, section: &str) -> DirectionalPasses {
        let clear = Some(Clear::Depth(0.));
        let still = g.kept(self.still, &self.still_desc, clear);
        let live = g.kept(self.live, &self.live_desc, clear);
        let [whole, patch, moving] =
            ["still shadow", "still shadow patch", "live shadow"].map(|n| g.raster(section, n));
        g.optional(whole);
        g.optional(patch);
        let still = g.depth(whole, still, 0, Load::Clear(0.));
        let still = g.depth(patch, still, 0, Load::Keep);
        let live = g.depth(moving, live, 0, Load::Clear(0.));
        DirectionalPasses {
            whole,
            patch,
            live: moving,
            maps: [still, live],
        }
    }
    pub fn around(&self, view: &Rows, at: [f32; 3], reach: f32) -> Option<Rect> {
        let side = self.side() as f32;
        let [u, v, _] = project(view, at);
        let half = reach * view[0][..3].iter().map(|v| v * v).sum::<f32>().sqrt() * 0.5 * side;
        let ends = |c: f32| {
            let end = |e: f32| e.clamp(0., side) as u32;
            (
                end((c * side - half).floor()),
                end((c * side + half).ceil()),
            )
        };
        let ((x, right), (y, bottom)) = (ends(u), ends(v));
        (x < right && y < bottom).then_some(Rect {
            x,
            y,
            w: right - x,
            h: bottom - y,
        })
    }
}

pub struct Cubes<K> {
    pub texture: Texture,
    desc: TextureDesc<'static>,
    slots: Vec<Option<(K, bool)>>,
    turn: usize,
}

impl<K: Copy + PartialEq> Cubes<K> {
    pub fn new(device: &mut impl Device, side: u32, count: u32, format: Format) -> Result<Self> {
        let desc = TextureDesc {
            format,
            ..map("cube shadows", side, count * 6)
        };
        Ok(Self {
            texture: device.create_texture(&desc)?,
            desc,
            slots: vec![None; count as usize],
            turn: 0,
        })
    }
    pub fn known(&self, ledger: &mut taktvale_frame::Ledger) {
        ledger.add_texture(self.texture, &self.desc)
    }
    pub fn declare(
        &self,
        g: &mut Graph,
        section: &str,
        name: &str,
        kept: bool,
    ) -> (Vec<PassId>, Image) {
        let mut image = g.kept(self.texture, &self.desc, kept.then_some(Clear::Depth(0.)));
        let mut passes = vec![];
        for layer in 0..self.desc.layers {
            let pass = g.raster(section, &format!("{name} {} face {}", layer / 6, layer % 6));
            if kept {
                g.optional(pass)
            }
            image = g.depth(pass, image, layer, Load::Clear(0.));
            passes.push(pass)
        }
        (passes, image)
    }
    pub fn reset(&mut self) {
        self.slots.fill(None)
    }
    /// Returns the slot of each light, and which lights to draw now: all that have
    /// no map yet, and `budget` of the changed ones, which take turns.
    pub fn assign(
        &mut self,
        wanted: &[K],
        mut changed: impl FnMut(usize) -> bool,
        budget: usize,
    ) -> (Vec<Option<usize>>, Vec<usize>) {
        for slot in &mut self.slots {
            if slot.is_some_and(|(k, _)| !wanted.contains(&k)) {
                *slot = None
            }
        }
        let (mut places, mut fresh, mut stale) = (vec![], vec![], vec![]);
        for (i, k) in wanted.iter().enumerate() {
            let own = self
                .slots
                .iter()
                .position(|s| s.is_some_and(|(o, _)| o == *k));
            let place = own.or_else(|| self.slots.iter().position(Option::is_none));
            places.push(place);
            let Some(place) = place else { continue };
            let (_, ready) = *self.slots[place].get_or_insert((*k, false));
            if !ready {
                fresh.push(i)
            } else if changed(i) {
                stale.push(i)
            }
        }
        if !stale.is_empty() {
            let turn = self.turn % stale.len();
            stale.rotate_left(turn);
            stale.truncate(budget)
        }
        self.turn += 1;
        fresh.append(&mut stale);
        (places, fresh)
    }
    pub fn drawn(&mut self, slots: impl IntoIterator<Item = usize>) {
        for slot in slots {
            if let Some((_, ready)) = &mut self.slots[slot] {
                *ready = true
            }
        }
    }
}
