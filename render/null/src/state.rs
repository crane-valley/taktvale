use std::collections::HashMap;
use taktvale_gpu::*;

#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub access: Access,
    pub defined: bool,
    pub written: bool,
}

impl Part {
    pub const NEW: Self = Self {
        access: Access::NONE,
        defined: false,
        written: false,
    };
}

/// What the submissions so far have done to the resources. Kept apart from the
/// objects, so that a refused submission can be taken back.
#[derive(Clone, Default)]
pub struct States {
    pub buffers: HashMap<Buffer, Part>,
    pub textures: HashMap<Texture, Vec<Part>>,
    pub alive: HashMap<Texture, bool>,
    pub surfaces: HashMap<Surface, Part>,
    pub indirect: HashMap<Buffer, Option<Vec<u32>>>,
}

#[derive(Clone, Debug)]
pub struct BufferObject {
    pub name: String,
    pub size: u64,
    pub uses: BufferUse,
}

#[derive(Clone, Debug)]
pub struct TextureObject {
    pub name: String,
    pub shape: Shape,
    pub format: Format,
    pub size: [u32; 2],
    pub layers: u32,
    pub mips: u32,
    pub samples: u32,
    pub uses: TextureUse,
    pub shares: Vec<Texture>,
    pub on_tile: bool,
    pub heap: Option<usize>,
}

impl TextureObject {
    pub fn new(desc: &TextureDesc) -> Self {
        Self {
            name: desc.name.to_owned(),
            shape: desc.shape,
            format: desc.format,
            size: desc.size,
            layers: desc.layers,
            mips: desc.mips,
            samples: desc.samples,
            uses: desc.uses,
            shares: vec![],
            on_tile: false,
            heap: None,
        }
    }
    pub fn desc(&self) -> TextureDesc<'_> {
        TextureDesc {
            name: &self.name,
            shape: self.shape,
            format: self.format,
            size: self.size,
            layers: self.layers,
            mips: self.mips,
            samples: self.samples,
            uses: self.uses,
        }
    }
    pub fn parts_all(&self) -> usize {
        (self.layers * self.mips) as usize
    }
    pub fn region(
        &self,
        mip: u32,
        layer: u32,
        origin: [u32; 2],
        size: [u32; 2],
    ) -> Result<(u32, u32)> {
        let desc = self.desc();
        if mip >= self.mips || layer >= desc.slices(mip) {
            return Err(Error::invalid(format!(
                "{} has no mip {mip} of layer {layer}",
                self.name
            )));
        }
        if self.format == Format::D24Unorm {
            return Err(Error::invalid(format!(
                "{}: D24 has no buffer layout",
                self.name
            )));
        }
        let (all, block) = (desc.mip_size(mip), self.format.block());
        for i in 0..2 {
            let end = origin[i].checked_add(size[i]);
            let inside = size[i] > 0 && end.is_some_and(|e| e <= all[i]);
            if !inside {
                return Err(Error::invalid(format!(
                    "{} mip {mip} is {all:?}, asked for {size:?} at {origin:?}",
                    self.name
                )));
            }
            let whole = size[i].is_multiple_of(block[i]) || end == Some(all[i]);
            if !origin[i].is_multiple_of(block[i]) || !whole {
                return Err(Error::invalid(format!(
                    "{}: {size:?} at {origin:?} cuts blocks of {block:?}",
                    self.name
                )));
            }
        }
        Ok((self.format.rows(size[1]), self.format.row_bytes(size[0])))
    }
    pub fn part(&self, mip: u32, layer: u32) -> usize {
        (layer * self.mips + mip) as usize
    }
    pub fn parts(&self, mips: (u32, u32), layers: (u32, u32)) -> impl Iterator<Item = usize> {
        let all = self.mips;
        (layers.0..layers.0 + layers.1)
            .flat_map(move |l| (mips.0..mips.0 + mips.1).map(move |m| (l * all + m) as usize))
    }
    pub fn holds(&self, mips: (u32, u32), layers: (u32, u32)) -> Result<()> {
        let fits = |(first, count): (u32, u32), all: u32| {
            count > 0 && first.checked_add(count).is_some_and(|end| end <= all)
        };
        if fits(mips, self.mips) && fits(layers, self.layers) {
            Ok(())
        } else {
            Err(Error::invalid(format!(
                "{} has {} mips and {} layers, asked for mips {mips:?} layers {layers:?}",
                self.name, self.mips, self.layers
            )))
        }
    }
}

#[derive(Clone, Debug)]
pub struct LayoutObject {
    pub name: String,
    pub slots: Vec<Slot>,
}

#[derive(Clone, Debug)]
pub struct GroupObject {
    pub name: String,
    pub layout: GroupLayout,
    pub bound: Vec<(Slot, Resource)>,
}

#[derive(Clone, Debug)]
pub struct SignatureObject {
    pub groups: [Option<GroupLayout>; GROUPS],
    pub data: DrawData,
}

#[derive(Clone, Debug)]
pub struct StreamObject {
    pub stride: u32,
    pub rate: Rate,
}

#[derive(Clone, Debug)]
pub struct PipelineObject {
    pub name: String,
    pub signature: Signature,
    pub streams: Vec<StreamObject>,
    pub outputs: Outputs,
    pub depth: Option<DepthState>,
}

#[derive(Clone, Debug)]
pub struct ComputeObject {
    pub name: String,
    pub signature: Signature,
}

#[derive(Clone, Debug)]
pub struct TargetObject {
    pub name: String,
    pub colors: Vec<ColorView>,
    pub resolves: Vec<Option<ColorView>>,
    pub samples: u32,
    pub depth: Option<DepthView>,
    pub inputs: Vec<Option<Texture>>,
    pub chains: Vec<(Surface, u32)>,
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceObject {
    pub info: SurfaceInfo,
    /// How the display is turned now. `info` has it after the next resize.
    pub turn: Turn,
    pub hidden: bool,
    pub state: Acquired,
}
