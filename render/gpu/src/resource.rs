use crate::{Error, Format, FormatUse, Result, Support, Surface, Texture, within};

flags!(BufferUse: u8 {
    CONSTANT = 1,
    STORAGE = 1 << 1,
    VERTEX = 1 << 2,
    INDEX = 1 << 3,
    COPY_SOURCE = 1 << 4,
    COPY_TARGET = 1 << 5,
    STORAGE_WRITE = 1 << 6,
    INDIRECT = 1 << 7,
});

flags!(TextureUse: u8 {
    SAMPLED = 1,
    PIXEL_INPUT = 1 << 1,
    COLOR = 1 << 2,
    DEPTH = 1 << 3,
    COPY_SOURCE = 1 << 4,
    COPY_TARGET = 1 << 5,
    /// Never together with samples. Compute writes a cube by its layers.
    STORAGE_WRITE = 1 << 6,
});

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BufferDesc<'a> {
    pub name: &'a str,
    pub size: u64,
    pub uses: BufferUse,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Shape {
    Flat,
    /// Square layers in groups of six: +x, -x, +y, -y, +z, -z.
    Cube,
    Volume {
        depth: u32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextureDesc<'a> {
    pub name: &'a str,
    pub shape: Shape,
    pub format: Format,
    pub size: [u32; 2],
    pub layers: u32,
    pub mips: u32,
    pub samples: u32,
    pub uses: TextureUse,
}

impl<'a> TextureDesc<'a> {
    pub const fn flat(name: &'a str, format: Format, size: [u32; 2], uses: TextureUse) -> Self {
        Self {
            name,
            shape: Shape::Flat,
            format,
            size,
            layers: 1,
            mips: 1,
            samples: 1,
            uses,
        }
    }
    pub fn mip_size(&self, mip: u32) -> [u32; 2] {
        self.size.map(|s| (s >> mip).max(1))
    }
    pub fn slices(&self, mip: u32) -> u32 {
        match self.shape {
            Shape::Volume { depth } => (depth >> mip).max(1),
            _ => self.layers,
        }
    }
    pub fn full_mips(size: [u32; 2]) -> u32 {
        size[0].max(size[1]).ilog2() + 1
    }
    pub fn bytes(&self) -> u64 {
        let mip = |m| self.format.bytes(self.mip_size(m)) * self.slices(m) as u64;
        (0..self.mips).map(mip).sum::<u64>() * self.samples as u64
    }
    pub fn check(&self, support: &Support) -> Result<()> {
        self.check_shape(support).map_err(|e| e.at(self.name))
    }
    /// What a loader can make. Its queue may copy nothing but colour.
    pub fn check_loaded(&self, support: &Support) -> Result<()> {
        self.check(support)?;
        if self.format.is_depth() || self.samples > 1 {
            let why = "a loader fills neither depth nor samples";
            return Err(Error::invalid(why).at(self.name));
        }
        Ok(())
    }
    fn check_shape(&self, support: &Support) -> Result<()> {
        let limits = &support.limits;
        let [w, h] = self.size;
        let mut longest = self.size;
        if let Shape::Volume { depth } = self.shape {
            longest[0] = longest[0].max(depth);
            if depth == 0 {
                return Err(Error::invalid("a volume needs a depth"));
            }
        }
        if w == 0
            || h == 0
            || self.layers == 0
            || self.mips == 0
            || self.mips > Self::full_mips(longest)
        {
            return Err(Error::invalid(
                "a texture needs texels, a layer and no more mips than fit its size",
            ));
        }
        let image = TextureUse::SAMPLED
            | TextureUse::COPY_SOURCE
            | TextureUse::COPY_TARGET
            | TextureUse::STORAGE_WRITE;
        match self.shape {
            Shape::Flat => {}
            Shape::Cube if w != h || !self.layers.is_multiple_of(6) => {
                return Err(Error::invalid("a cube has square sides and six layers"));
            }
            Shape::Volume { .. } => {
                within(
                    "texture_depth",
                    longest[0].max(h) as u64,
                    limits.texture_depth as u64,
                )?;
                if self.layers != 1 || !image.contains(self.uses) {
                    return Err(Error::invalid(
                        "a volume has one layer and is no attachment",
                    ));
                }
            }
            Shape::Cube => {}
        }
        within("texture_side", w.max(h) as u64, limits.texture_side as u64)?;
        within(
            "texture_layers",
            self.layers as u64,
            limits.texture_layers as u64,
        )?;
        check_samples(self.samples, support)?;
        if self.samples > 1 {
            let copied = self.uses.intersects(
                TextureUse::COPY_SOURCE
                    | TextureUse::COPY_TARGET
                    | TextureUse::PIXEL_INPUT
                    | TextureUse::STORAGE_WRITE,
            );
            if self.shape != Shape::Flat
                || self.mips != 1
                || copied
                || self.uses.contains(TextureUse::SAMPLED)
            {
                return Err(Error::invalid(
                    "a multisampled texture is a flat attachment without mips",
                ));
            }
            if !support.formats.allows(self.format, FormatUse::MULTISAMPLE) {
                return Err(Error::unsupported(format!(
                    "{:?} with {} samples",
                    self.format, self.samples
                )));
            }
        }
        if self.format.is_bc() && self.size.iter().any(|s| !s.is_multiple_of(4)) {
            return Err(Error::invalid(format!(
                "{:?} needs sides that are multiples of 4",
                self.format
            )));
        }
        for (uses, need) in [
            (TextureUse::SAMPLED, FormatUse::SAMPLED),
            (TextureUse::PIXEL_INPUT, FormatUse::SAMPLED),
            (TextureUse::COLOR, FormatUse::COLOR),
            (TextureUse::DEPTH, FormatUse::DEPTH),
            (TextureUse::STORAGE_WRITE, FormatUse::STORAGE),
        ] {
            if self.uses.contains(uses) && !support.formats.allows(self.format, need) {
                return Err(Error::unsupported(format!("{:?} as {need:?}", self.format)));
            }
        }
        Ok(())
    }
}

pub(crate) fn check_samples(samples: u32, support: &Support) -> Result<()> {
    if samples.is_power_of_two() && support.limits.sample_counts & samples != 0 {
        Ok(())
    } else {
        Err(Error::unsupported(format!("{samples} samples")))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Dimension {
    D2,
    D2Array,
    Cube,
    CubeArray,
    D3,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TextureView {
    pub texture: Texture,
    pub dimension: Dimension,
    pub mips: (u32, u32),
    pub layers: (u32, u32),
}

impl TextureView {
    pub fn plain(texture: Texture) -> Self {
        Self {
            texture,
            dimension: Dimension::D2,
            mips: (0, 1),
            layers: (0, 1),
        }
    }
    pub fn full(texture: Texture, desc: &TextureDesc) -> Self {
        let dimension = match (desc.shape, desc.layers) {
            (Shape::Flat, 1) => Dimension::D2,
            (Shape::Flat, _) => Dimension::D2Array,
            (Shape::Cube, 6) => Dimension::Cube,
            (Shape::Cube, _) => Dimension::CubeArray,
            (Shape::Volume { .. }, _) => Dimension::D3,
        };
        Self {
            texture,
            dimension,
            mips: (0, desc.mips),
            layers: (0, desc.layers),
        }
    }
    pub fn fits(&self, shape: Shape) -> bool {
        let layers = self.layers.1;
        match self.dimension {
            Dimension::D2 => self.layers == (0, 1) && !matches!(shape, Shape::Volume { .. }),
            Dimension::D2Array => !matches!(shape, Shape::Volume { .. }),
            Dimension::Cube => {
                layers == 6 && self.layers.0.is_multiple_of(6) && shape == Shape::Cube
            }
            Dimension::CubeArray => {
                layers.is_multiple_of(6) && self.layers.0.is_multiple_of(6) && shape == Shape::Cube
            }
            Dimension::D3 => matches!(shape, Shape::Volume { .. }),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ColorView {
    Texture {
        texture: Texture,
        mip: u32,
        layer: u32,
    },
    Surface(Surface),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DepthView {
    pub texture: Texture,
    pub layer: u32,
}

/// All attachments but `resolves` have the same number of samples. `inputs` are
/// the textures that the pass reads at the pixel it writes, by input number.
///
/// The target of a surface ends when `SurfaceInfo::chain` counts up. It can only
/// be destroyed then.
#[derive(Clone, Copy, Default, Debug)]
pub struct TargetDesc<'a> {
    pub name: &'a str,
    pub colors: &'a [ColorView],
    /// Where the samples of the colour of the same number are averaged at the
    /// end of the pass. Empty, or one entry for each colour. A surface is only
    /// drawn into and cannot be one.
    pub resolves: &'a [Option<ColorView>],
    pub depth: Option<DepthView>,
    pub inputs: &'a [Option<Texture>],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TransientDesc<'a> {
    pub texture: TextureDesc<'a>,
    pub span: (u32, u32),
    /// Never loaded, stored or read outside one pass, so a tile GPU needs no
    /// memory for it.
    pub on_tile: bool,
}

/// `shares` lists the entries of the same call that occupy some of the same
/// memory. The caller orders their uses.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Transient {
    pub texture: Texture,
    pub shares: Vec<usize>,
}
