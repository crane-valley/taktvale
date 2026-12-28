use crate::{
    Buffer, Dimension, Error, Format, FormatUse, GroupLayout, Result, Stages, Support, TextureView,
    within,
};

pub const REGISTERS: u8 = 16;

/// Groups 0 to 2. The per-draw data is group 3.
pub const GROUPS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Compare {
    Always,
    Less,
    LessEqual,
    Equal,
    GreaterEqual,
    Greater,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Filter {
    Nearest,
    Linear,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Address {
    Clamp,
    Repeat,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SamplerDesc {
    pub filter: Filter,
    pub mips: Filter,
    pub address: Address,
    pub anisotropy: u8,
    pub compare: Option<Compare>,
}

impl SamplerDesc {
    pub const POINT: Self = Self {
        filter: Filter::Nearest,
        mips: Filter::Nearest,
        address: Address::Clamp,
        anisotropy: 1,
        compare: None,
    };
    pub const LINEAR: Self = Self {
        filter: Filter::Linear,
        ..Self::POINT
    };
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sample {
    Filtered,
    Float,
    Depth,
    Uint,
    Sint,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Binding {
    Constant {
        size: u32,
    },
    Storage {
        stride: u32,
    },
    StorageWrite {
        stride: u32,
    },
    /// One mip. `D2` is the first layer, any other is written as `D2Array`.
    /// `read` lets the same binding read it. The dispatches of one pass have no
    /// order, so no two of them touch a texel that one writes.
    TextureWrite {
        dimension: Dimension,
        format: Format,
        read: bool,
    },
    Sampled {
        dimension: Dimension,
        sample: Sample,
    },
    /// Class t. Only the texel under the pixel that is being written, taken
    /// from input `input` of the target.
    PixelInput {
        input: u8,
        sample: Sample,
    },
    Sampler(SamplerDesc),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    B,
    T,
    U,
    S,
}

impl Class {
    pub const fn shift(self) -> u32 {
        REGISTERS as u32 * self as u32
    }
}

impl Binding {
    pub const fn class(&self) -> Class {
        match self {
            Self::Constant { .. } => Class::B,
            Self::Storage { .. } | Self::Sampled { .. } | Self::PixelInput { .. } => Class::T,
            Self::StorageWrite { .. } | Self::TextureWrite { .. } => Class::U,
            Self::Sampler(_) => Class::S,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Slot {
    pub register: u8,
    pub stages: Stages,
    pub binding: Binding,
}

impl Slot {
    pub const fn new(register: u8, stages: Stages, binding: Binding) -> Self {
        Self {
            register,
            stages,
            binding,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GroupLayoutDesc<'a> {
    pub name: &'a str,
    pub slots: &'a [Slot],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BufferRange {
    pub buffer: Buffer,
    pub offset: u64,
    pub size: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Resource {
    Constant(BufferRange),
    Storage(BufferRange),
    StorageWrite(BufferRange),
    Texture(TextureView),
    TextureWrite(TextureView),
}

impl Resource {
    pub const fn class(&self) -> Class {
        match self {
            Self::Constant(_) => Class::B,
            Self::Storage(_) | Self::Texture(_) => Class::T,
            Self::StorageWrite(_) | Self::TextureWrite(_) => Class::U,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bound {
    pub register: u8,
    pub resource: Resource,
}

/// Every slot of the layout but the samplers, in any order. A storage range
/// starts at a multiple of its stride and of `Limits::storage_align`.
#[derive(Clone, Copy, Debug)]
pub struct GroupDesc<'a> {
    pub name: &'a str,
    pub layout: GroupLayout,
    pub bound: &'a [Bound],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DrawData {
    None,
    Inline { bytes: u32, stages: Stages },
    Range { bytes: u32, stages: Stages },
}

impl DrawData {
    pub const fn bytes(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Inline { bytes, .. } | Self::Range { bytes, .. } => bytes,
        }
    }
    pub const fn stages(self) -> Stages {
        match self {
            Self::None => Stages::NONE,
            Self::Inline { stages, .. } | Self::Range { stages, .. } => stages,
        }
    }
}

/// Everything the pipelines of one kind can reach. Groups and per-draw data
/// stay bound across pipelines that share a signature. A pipeline of another
/// signature forgets all of them.
#[derive(Clone, Copy, Debug)]
pub struct SignatureDesc<'a> {
    pub name: &'a str,
    pub groups: [Option<GroupLayout>; GROUPS],
    pub data: DrawData,
}

impl SamplerDesc {
    fn check(&self, support: &Support) -> Result<()> {
        if self.anisotropy == 0 || !self.anisotropy.is_power_of_two() {
            return Err(Error::invalid(
                "anisotropy is a power of two, and 1 without it",
            ));
        }
        if self.anisotropy > 1 && (self.filter, self.mips) != (Filter::Linear, Filter::Linear) {
            return Err(Error::invalid("anisotropy needs linear filters"));
        }
        if self.anisotropy > support.caps.anisotropy {
            return Err(Error::unsupported(format!(
                "anisotropy {}, the device offers {}",
                self.anisotropy, support.caps.anisotropy
            )));
        }
        Ok(())
    }
}

impl GroupLayoutDesc<'_> {
    pub fn check(&self, support: &Support) -> Result<()> {
        let limits = &support.limits;
        for (i, slot) in self.slots.iter().enumerate() {
            let place = |e: Error| {
                e.at(&format!(
                    "{} {:?}{}",
                    self.name,
                    slot.binding.class(),
                    slot.register
                ))
            };
            if slot.register >= REGISTERS {
                return Err(place(Error::invalid(format!(
                    "a class has {REGISTERS} registers"
                ))));
            }
            let same =
                |s: &Slot| (s.register, s.binding.class()) == (slot.register, slot.binding.class());
            if self.slots[..i].iter().any(same) {
                return Err(place(Error::invalid("register used twice")));
            }
            if slot.stages.is_empty() {
                return Err(place(Error::invalid("no stage can see it")));
            }
            match slot.binding {
                Binding::Constant { size } => {
                    if size == 0 || size % 16 != 0 {
                        return Err(place(Error::invalid(
                            "a constant buffer is a whole number of 16 byte rows",
                        )));
                    }
                    within("constant_range", size as u64, limits.constant_range as u64)
                        .map_err(place)?
                }
                Binding::Storage { stride } | Binding::StorageWrite { stride }
                    if stride == 0 || stride % 4 != 0 =>
                {
                    return Err(place(Error::invalid(
                        "the stride of a storage buffer is a multiple of 4",
                    )));
                }
                Binding::StorageWrite { .. } if slot.stages != Stages::COMPUTE => {
                    return Err(place(Error::invalid(
                        "only the compute stage writes storage",
                    )));
                }
                Binding::TextureWrite {
                    dimension,
                    format,
                    read,
                } => {
                    if slot.stages != Stages::COMPUTE {
                        return Err(place(Error::invalid(
                            "only the compute stage writes textures",
                        )));
                    }
                    if matches!(dimension, Dimension::Cube | Dimension::CubeArray) {
                        return Err(place(Error::invalid("a cube is written by its layers")));
                    }
                    let mut need = FormatUse::STORAGE;
                    if read {
                        need |= FormatUse::STORAGE_READ
                    }
                    if !support.formats.allows(format, need) {
                        let why = format!("{format:?} as {need:?}");
                        return Err(place(Error::unsupported(why)));
                    }
                }
                Binding::PixelInput { input, .. } => {
                    if slot.stages != Stages::FRAGMENT {
                        return Err(place(Error::invalid("only the fragment stage has a pixel")));
                    }
                    within(
                        "stage_pixel_inputs",
                        input as u64 + 1,
                        limits.stage_pixel_inputs as u64,
                    )
                    .map_err(place)?
                }
                Binding::Sampler(desc) => desc.check(support).map_err(place)?,
                _ => {}
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct StageCount {
    pub samplers: u32,
    pub constants: u32,
    pub storage: u32,
    pub storage_textures: u32,
    pub sampled: u32,
    pub pixel_inputs: u32,
}

impl StageCount {
    pub fn of<'a>(
        stage: Stages,
        slots: impl IntoIterator<Item = &'a Slot>,
        data: DrawData,
    ) -> Self {
        let mut n = Self::default();
        for slot in slots {
            if !slot.stages.contains(stage) {
                continue;
            }
            *match slot.binding {
                Binding::Constant { .. } => &mut n.constants,
                Binding::Storage { .. } | Binding::StorageWrite { .. } => &mut n.storage,
                Binding::TextureWrite { .. } => &mut n.storage_textures,
                Binding::Sampled { .. } => &mut n.sampled,
                Binding::PixelInput { .. } => &mut n.pixel_inputs,
                Binding::Sampler(_) => &mut n.samplers,
            } += 1
        }
        if let DrawData::Range { stages, .. } = data
            && stages.contains(stage)
        {
            n.constants += 1
        }
        n
    }
    pub fn check(&self, colors: u32, support: &Support) -> Result<()> {
        let l = &support.limits;
        within(
            "stage_samplers",
            self.samplers as u64,
            l.stage_samplers as u64,
        )?;
        within(
            "stage_constants",
            self.constants as u64,
            l.stage_constants as u64,
        )?;
        within("stage_storage", self.storage as u64, l.stage_storage as u64)?;
        within(
            "stage_storage_textures",
            self.storage_textures as u64,
            l.stage_storage_textures as u64,
        )?;
        within("stage_sampled", self.sampled as u64, l.stage_sampled as u64)?;
        within(
            "stage_pixel_inputs",
            self.pixel_inputs as u64,
            l.stage_pixel_inputs as u64,
        )?;
        let read = self.constants + self.storage + self.sampled + self.pixel_inputs;
        let all = read + self.storage_textures + colors;
        within("stage_resources", all as u64, l.stage_resources as u64)?;
        if colors > 0 {
            within(
                "fragment_outputs",
                (colors + self.storage) as u64,
                l.fragment_outputs as u64,
            )?
        }
        Ok(())
    }
}

impl DrawData {
    pub fn check(self, support: &Support) -> Result<()> {
        let (bytes, name, max) = match self {
            Self::None => return Ok(()),
            Self::Inline { bytes, .. } => (bytes, "inline_bytes", support.limits.inline_bytes),
            Self::Range { bytes, .. } => (bytes, "constant_range", support.limits.constant_range),
        };
        if bytes == 0 || bytes % 4 != 0 {
            return Err(Error::invalid(
                "per-draw data is a whole number of 4 byte words",
            ));
        }
        within(name, bytes as u64, max as u64)
    }
}
