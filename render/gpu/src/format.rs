flags!(FormatUse: u16 {
    SAMPLED = 1,
    /// Linear filtering without comparison.
    LINEAR = 1 << 1,
    COLOR = 1 << 2,
    BLEND = 1 << 3,
    DEPTH = 1 << 4,
    MULTISAMPLE = 1 << 5,
    RESOLVE = 1 << 6,
    /// A compute shader may write it, see `Binding::TextureWrite`.
    STORAGE = 1 << 7,
    /// The same binding may read it too.
    STORAGE_READ = 1 << 8,
});

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormatClass {
    Float,
    Uint,
    Sint,
    Depth,
}

macro_rules! formats {
    ($($name:ident [$w:literal, $h:literal] $bytes:literal $class:ident;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Format { $($name,)* }

        impl Format {
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            pub const fn block(self) -> [u32; 2] {
                match self { $(Self::$name => [$w, $h],)* }
            }
            pub const fn block_bytes(self) -> u32 {
                match self { $(Self::$name => $bytes,)* }
            }
            pub const fn class(self) -> FormatClass {
                match self { $(Self::$name => FormatClass::$class,)* }
            }
        }
    };
}
formats! {
    R8Unorm [1, 1] 1 Float;
    R8Snorm [1, 1] 1 Float;
    R8Uint [1, 1] 1 Uint;
    R8Sint [1, 1] 1 Sint;
    Rg8Unorm [1, 1] 2 Float;
    Rg8Snorm [1, 1] 2 Float;
    Rg8Uint [1, 1] 2 Uint;
    Rg8Sint [1, 1] 2 Sint;
    Rgba8Unorm [1, 1] 4 Float;
    Rgba8Srgb [1, 1] 4 Float;
    Rgba8Snorm [1, 1] 4 Float;
    Rgba8Uint [1, 1] 4 Uint;
    Rgba8Sint [1, 1] 4 Sint;
    Bgra8Unorm [1, 1] 4 Float;
    Bgra8Srgb [1, 1] 4 Float;
    B5g6r5Unorm [1, 1] 2 Float;
    Bgr5a1Unorm [1, 1] 2 Float;
    Rgb10a2Unorm [1, 1] 4 Float;
    Rgb10a2Uint [1, 1] 4 Uint;
    Rg11b10Float [1, 1] 4 Float;
    Rgb9e5Float [1, 1] 4 Float;
    R16Unorm [1, 1] 2 Float;
    R16Snorm [1, 1] 2 Float;
    R16Uint [1, 1] 2 Uint;
    R16Sint [1, 1] 2 Sint;
    R16Float [1, 1] 2 Float;
    Rg16Unorm [1, 1] 4 Float;
    Rg16Snorm [1, 1] 4 Float;
    Rg16Uint [1, 1] 4 Uint;
    Rg16Sint [1, 1] 4 Sint;
    Rg16Float [1, 1] 4 Float;
    Rgba16Unorm [1, 1] 8 Float;
    Rgba16Snorm [1, 1] 8 Float;
    Rgba16Uint [1, 1] 8 Uint;
    Rgba16Sint [1, 1] 8 Sint;
    Rgba16Float [1, 1] 8 Float;
    R32Uint [1, 1] 4 Uint;
    R32Sint [1, 1] 4 Sint;
    R32Float [1, 1] 4 Float;
    Rg32Uint [1, 1] 8 Uint;
    Rg32Sint [1, 1] 8 Sint;
    Rg32Float [1, 1] 8 Float;
    Rgba32Uint [1, 1] 16 Uint;
    Rgba32Sint [1, 1] 16 Sint;
    Rgba32Float [1, 1] 16 Float;
    D16Unorm [1, 1] 2 Depth;
    D24Unorm [1, 1] 4 Depth;
    D32Float [1, 1] 4 Depth;
    Bc1Unorm [4, 4] 8 Float;
    Bc1Srgb [4, 4] 8 Float;
    Bc3Unorm [4, 4] 16 Float;
    Bc3Srgb [4, 4] 16 Float;
    Bc7Unorm [4, 4] 16 Float;
    Bc7Srgb [4, 4] 16 Float;
    Bc4Unorm [4, 4] 8 Float;
    Bc4Snorm [4, 4] 8 Float;
    Bc5Unorm [4, 4] 16 Float;
    Bc5Snorm [4, 4] 16 Float;
    Bc6hUfloat [4, 4] 16 Float;
    Bc6hSfloat [4, 4] 16 Float;
    Astc4x4Unorm [4, 4] 16 Float;
    Astc4x4Srgb [4, 4] 16 Float;
    Astc5x4Unorm [5, 4] 16 Float;
    Astc5x4Srgb [5, 4] 16 Float;
    Astc5x5Unorm [5, 5] 16 Float;
    Astc5x5Srgb [5, 5] 16 Float;
    Astc6x5Unorm [6, 5] 16 Float;
    Astc6x5Srgb [6, 5] 16 Float;
    Astc6x6Unorm [6, 6] 16 Float;
    Astc6x6Srgb [6, 6] 16 Float;
    Astc8x5Unorm [8, 5] 16 Float;
    Astc8x5Srgb [8, 5] 16 Float;
    Astc8x6Unorm [8, 6] 16 Float;
    Astc8x6Srgb [8, 6] 16 Float;
    Astc8x8Unorm [8, 8] 16 Float;
    Astc8x8Srgb [8, 8] 16 Float;
    Astc10x5Unorm [10, 5] 16 Float;
    Astc10x5Srgb [10, 5] 16 Float;
    Astc10x6Unorm [10, 6] 16 Float;
    Astc10x6Srgb [10, 6] 16 Float;
    Astc10x8Unorm [10, 8] 16 Float;
    Astc10x8Srgb [10, 8] 16 Float;
    Astc10x10Unorm [10, 10] 16 Float;
    Astc10x10Srgb [10, 10] 16 Float;
    Astc12x10Unorm [12, 10] 16 Float;
    Astc12x10Srgb [12, 10] 16 Float;
    Astc12x12Unorm [12, 12] 16 Float;
    Astc12x12Srgb [12, 12] 16 Float;
}

impl Format {
    /// The others have no form in SPIR-V that a shader could write.
    pub const fn is_storable(self) -> bool {
        use Format::*;
        matches!(
            self,
            R8Unorm
                | R8Snorm
                | R8Uint
                | R8Sint
                | Rg8Unorm
                | Rg8Snorm
                | Rg8Uint
                | Rg8Sint
                | Rgba8Unorm
                | Rgba8Snorm
                | Rgba8Uint
                | Rgba8Sint
                | Rgb10a2Unorm
                | Rgb10a2Uint
                | Rg11b10Float
                | R16Unorm
                | R16Snorm
                | R16Uint
                | R16Sint
                | R16Float
                | Rg16Unorm
                | Rg16Snorm
                | Rg16Uint
                | Rg16Sint
                | Rg16Float
                | Rgba16Unorm
                | Rgba16Snorm
                | Rgba16Uint
                | Rgba16Sint
                | Rgba16Float
                | R32Uint
                | R32Sint
                | R32Float
                | Rg32Uint
                | Rg32Sint
                | Rg32Float
                | Rgba32Uint
                | Rgba32Sint
                | Rgba32Float
        )
    }
    pub const fn is_depth(self) -> bool {
        matches!(self.class(), FormatClass::Depth)
    }
    pub const fn is_compressed(self) -> bool {
        self.block()[0] > 1
    }
    pub const fn is_bc(self) -> bool {
        use Format::*;
        matches!(
            self,
            Bc1Unorm
                | Bc1Srgb
                | Bc3Unorm
                | Bc3Srgb
                | Bc4Unorm
                | Bc4Snorm
                | Bc5Unorm
                | Bc5Snorm
                | Bc6hUfloat
                | Bc6hSfloat
                | Bc7Unorm
                | Bc7Srgb
        )
    }
    pub const fn rows(self, height: u32) -> u32 {
        height.div_ceil(self.block()[1])
    }
    pub const fn row_bytes(self, width: u32) -> u32 {
        width.div_ceil(self.block()[0]) * self.block_bytes()
    }
    pub const fn bytes(self, size: [u32; 2]) -> u64 {
        self.row_bytes(size[0]) as u64 * self.rows(size[1]) as u64
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FormatTable([FormatUse; Format::ALL.len()]);

impl FormatTable {
    pub const fn empty() -> Self {
        Self([FormatUse::NONE; Format::ALL.len()])
    }
    pub const fn set(mut self, formats: &[Format], uses: FormatUse) -> Self {
        let mut i = 0;
        while i < formats.len() {
            let slot = formats[i] as usize;
            self.0[slot] = self.0[slot].with(uses);
            i += 1;
        }
        self
    }
    pub fn both(&self, other: &Self) -> Self {
        let mut out = self.clone();
        for (a, b) in out.0.iter_mut().zip(&other.0) {
            *a = FormatUse(a.0 & b.0)
        }
        out
    }
    pub const fn uses(&self, format: Format) -> FormatUse {
        self.0[format as usize]
    }
    pub const fn allows(&self, format: Format, uses: FormatUse) -> bool {
        self.uses(format).contains(uses)
    }
    pub fn first(&self, candidates: &[Format], uses: FormatUse) -> Option<Format> {
        candidates.iter().copied().find(|f| self.allows(*f, uses))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_round_up_at_the_edge() {
        assert_eq!(Format::Rgba8Srgb.bytes([1024, 512]), 1024 * 512 * 4);
        assert_eq!(Format::Bc7Srgb.bytes([1024, 1024]), 1024 * 1024);
        assert_eq!(Format::Bc1Srgb.bytes([2, 1]), 8);
        assert_eq!(
            (
                Format::Astc8x5Srgb.row_bytes(17),
                Format::Astc8x5Srgb.rows(11)
            ),
            (48, 3)
        );
    }
}
