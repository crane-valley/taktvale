use crate::{Error, Format, FormatTable, FormatUse, Result, ShaderFeatures};
use Format::*;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Limits {
    pub texture_side: u32,
    pub texture_depth: u32,
    pub texture_layers: u32,
    /// The sample counts that work, added up: 1 + 4 means 1 and 4.
    pub sample_counts: u32,
    pub groups: u32,
    pub constant_range: u32,
    pub storage_range: u64,
    pub inline_bytes: u32,
    pub constant_align: u32,
    pub storage_align: u32,
    /// Where an image inside a buffer starts and how its rows are spaced, for
    /// `Copies::unpack_texture`.
    pub copy_offset_align: u32,
    pub copy_row_align: u32,
    pub stage_samplers: u32,
    pub stage_constants: u32,
    pub stage_storage: u32,
    pub stage_storage_textures: u32,
    pub stage_sampled: u32,
    pub stage_pixel_inputs: u32,
    pub stage_resources: u32,
    pub color_attachments: u32,
    /// Colour outputs and storage buffers together, in the fragment stage.
    pub fragment_outputs: u32,
    /// Bytes per pixel of all colour attachments of a pass, which have to fit
    /// into the tile memory of a tile GPU.
    pub color_bytes: u32,
    pub vertex_buffers: u32,
    pub vertex_attributes: u32,
    pub vertex_stride: u32,
    pub vertex_offset: u32,
    pub compute_group_size: [u32; 3],
    pub compute_threads: u32,
    pub compute_groups: u32,
    pub upload_bytes: u64,
}

/// What a device may lack. A caller that uses one of these has a tested
/// fallback for its absence.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Caps {
    pub anisotropy: u8,
    pub timing: bool,
    pub tile_memory: bool,
    pub sampled_depth_attachment: bool,
    pub indirect_first_instance: bool,
    pub shaders: ShaderFeatures,
    /// The least and the most threads that run together.
    pub subgroup_size: [u32; 2],
}

flags!(Beyond: u8 {
    MESH_SHADING = 1,
    RAY_QUERY = 1 << 1,
    RAY_PIPELINES = 1 << 2,
    SHADING_RATE_DRAW = 1 << 3,
    SHADING_RATE_IMAGE = 1 << 4,
    /// Arrays of textures whose length no layout names.
    UNBOUNDED_TEXTURES = 1 << 5,
});

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Support {
    pub limits: Limits,
    pub caps: Caps,
    /// What the device could do for calls outside of the contract. It does not
    /// say that a backend has switched it on.
    pub beyond: Beyond,
    pub formats: FormatTable,
}

impl Support {
    pub fn check(&self) -> Result<()> {
        let f = &self.formats;
        let depth = FormatUse::DEPTH | FormatUse::SAMPLED;
        if !f.allows(D16Unorm, depth) {
            return Err(Error::unsupported("D16 as a sampled depth attachment"));
        }
        if !f.allows(D32Float, depth) && !f.allows(D24Unorm, depth) {
            return Err(Error::unsupported(
                "neither D32 nor D24 is a sampled depth attachment",
            ));
        }
        if self.limits.sample_counts & 5 != 5 {
            return Err(Error::unsupported("1 and 4 samples"));
        }
        Ok(())
    }
    /// What works on both, to run a large device like a small one.
    pub fn both(&self, other: &Self) -> Self {
        let (a, b) = (&self.limits, &other.limits);
        macro_rules! limits {
            ($pick:ident: $($name:ident)*; $far:ident: $($align:ident)*) => {
                Limits {
                    $($name: a.$name.$pick(b.$name),)*
                    $($align: a.$align.$far(b.$align),)*
                    sample_counts: a.sample_counts & b.sample_counts,
                    compute_group_size: [0, 1, 2]
                        .map(|i| a.compute_group_size[i].min(b.compute_group_size[i])),
                }
            };
        }
        let limits = limits! {
            min: texture_side texture_depth texture_layers groups constant_range storage_range
                inline_bytes stage_samplers stage_constants stage_storage
                stage_storage_textures stage_sampled
                stage_pixel_inputs stage_resources color_attachments fragment_outputs color_bytes
                vertex_buffers vertex_attributes vertex_stride vertex_offset compute_threads
                compute_groups upload_bytes;
            max: constant_align storage_align copy_offset_align copy_row_align
        };
        let (a, b) = (&self.caps, &other.caps);
        let shaders = a.shaders.without(a.shaders.without(b.shaders));
        let subgroup_size = if shaders.contains(ShaderFeatures::SUBGROUPS) {
            let ([a, b], [c, d]) = (a.subgroup_size, b.subgroup_size);
            [a.min(c), b.max(d)]
        } else {
            [0; 2]
        };
        Self {
            limits,
            caps: Caps {
                anisotropy: a.anisotropy.min(b.anisotropy),
                timing: a.timing && b.timing,
                tile_memory: a.tile_memory || b.tile_memory,
                sampled_depth_attachment: a.sampled_depth_attachment && b.sampled_depth_attachment,
                indirect_first_instance: a.indirect_first_instance && b.indirect_first_instance,
                shaders,
                subgroup_size,
            },
            beyond: self.beyond.without(self.beyond.without(other.beyond)),
            formats: self.formats.both(&other.formats),
        }
    }
    /// The depth format of a scene. `D16` is too coarse for one, and
    /// `check` makes sure that one of these two is there.
    pub fn precise_depth(&self) -> Format {
        if self
            .formats
            .allows(D32Float, FormatUse::DEPTH | FormatUse::SAMPLED)
        {
            D32Float
        } else {
            D24Unorm
        }
    }
}

const FILTERED: FormatUse = FormatUse::SAMPLED.with(FormatUse::LINEAR);
const PLAIN: FormatUse = FormatUse::SAMPLED.with(FormatUse::COLOR);
const BLENDED: FormatUse = FILTERED
    .with(FormatUse::COLOR)
    .with(FormatUse::BLEND)
    .with(FormatUse::MULTISAMPLE)
    .with(FormatUse::RESOLVE);
const DEPTH: FormatUse = FormatUse::SAMPLED
    .with(FormatUse::DEPTH)
    .with(FormatUse::MULTISAMPLE);

const PORTABLE_FORMATS: FormatTable = FormatTable::empty()
    .set(
        &[
            R8Unorm,
            Rg8Unorm,
            Rgba8Unorm,
            Rgba8Srgb,
            Bgra8Unorm,
            Bgra8Srgb,
            B5g6r5Unorm,
            Bgr5a1Unorm,
            Rgb10a2Unorm,
            R16Float,
            Rg16Float,
            Rgba16Float,
        ],
        BLENDED,
    )
    .set(
        &[
            R8Uint,
            R8Sint,
            Rg8Uint,
            Rg8Sint,
            Rgba8Uint,
            Rgba8Sint,
            Rgb10a2Uint,
            R16Uint,
            R16Sint,
            Rg16Uint,
            Rg16Sint,
            Rgba16Uint,
            Rgba16Sint,
            R32Uint,
            R32Sint,
            R32Float,
            Rg32Uint,
            Rg32Sint,
            Rg32Float,
            Rgba32Uint,
            Rgba32Sint,
            Rgba32Float,
        ],
        PLAIN,
    )
    .set(
        &[R8Snorm, Rg8Snorm, Rgba8Snorm, Rg11b10Float, Rgb9e5Float],
        FILTERED,
    )
    .set(
        &[
            Astc4x4Unorm,
            Astc4x4Srgb,
            Astc5x4Unorm,
            Astc5x4Srgb,
            Astc5x5Unorm,
            Astc5x5Srgb,
            Astc6x5Unorm,
            Astc6x5Srgb,
            Astc6x6Unorm,
            Astc6x6Srgb,
            Astc8x5Unorm,
            Astc8x5Srgb,
            Astc8x6Unorm,
            Astc8x6Srgb,
            Astc8x8Unorm,
            Astc8x8Srgb,
            Astc10x5Unorm,
            Astc10x5Srgb,
            Astc10x6Unorm,
            Astc10x6Srgb,
            Astc10x8Unorm,
            Astc10x8Srgb,
            Astc10x10Unorm,
            Astc10x10Srgb,
            Astc12x10Unorm,
            Astc12x10Srgb,
            Astc12x12Unorm,
            Astc12x12Srgb,
        ],
        FILTERED,
    )
    .set(
        &[
            Rgba8Unorm,
            Rgba8Snorm,
            Rgba8Uint,
            Rgba8Sint,
            Rgba16Uint,
            Rgba16Sint,
            Rgba16Float,
            R32Uint,
            R32Sint,
            R32Float,
            Rgba32Uint,
            Rgba32Sint,
            Rgba32Float,
        ],
        FormatUse::STORAGE,
    )
    .set(&[R32Uint, R32Sint, R32Float], FormatUse::STORAGE_READ)
    .set(&[D16Unorm], DEPTH)
    .set(&[D32Float], FormatUse::SAMPLED);

const fn portable(precise: Format) -> Support {
    Support {
        limits: Limits {
            texture_side: 4096,
            texture_depth: 512,
            texture_layers: 256,
            sample_counts: 1 + 4,
            groups: 4,
            constant_range: 16384,
            storage_range: 134_217_728,
            inline_bytes: 128,
            constant_align: 256,
            storage_align: 256,
            copy_offset_align: 512,
            copy_row_align: 256,
            stage_samplers: 16,
            stage_constants: 12,
            stage_storage: 4,
            stage_storage_textures: 4,
            stage_sampled: 16,
            stage_pixel_inputs: 4,
            stage_resources: 44,
            color_attachments: 4,
            fragment_outputs: 8,
            color_bytes: 32,
            vertex_buffers: 16,
            vertex_attributes: 16,
            vertex_stride: 2048,
            vertex_offset: 2047,
            compute_group_size: [128, 128, 64],
            compute_threads: 128,
            compute_groups: 65535,
            upload_bytes: 32 << 20,
        },
        caps: Caps {
            anisotropy: 1,
            timing: false,
            tile_memory: true,
            sampled_depth_attachment: false,
            indirect_first_instance: false,
            shaders: ShaderFeatures::NONE,
            subgroup_size: [0; 2],
        },
        beyond: Beyond::NONE,
        formats: PORTABLE_FORMATS.set(&[precise], DEPTH),
    }
}

/// Two of them, because VP_ANDROID_vulkan_profile_2022 leaves open which of `D32`
/// and `D24` can be drawn into. MAPPING.md names every entry.
pub const PORTABLE_D32: Support = portable(D32Float);
pub const PORTABLE_D24: Support = portable(D24Unorm);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portable_tables_have_the_gaps_that_matter() {
        for s in [PORTABLE_D32, PORTABLE_D24] {
            s.check().unwrap();
            for missing in [
                Rgba16Unorm,
                Rgba16Snorm,
                Rg16Unorm,
                R16Unorm,
                Rg11b10Float,
                Astc4x4Unorm,
            ] {
                assert!(!s.formats.allows(missing, FormatUse::COLOR), "{missing:?}")
            }
            assert!(s.formats.allows(
                Rgba16Float,
                FormatUse::COLOR | FormatUse::BLEND | FormatUse::LINEAR
            ));
            assert_eq!(
                s.formats.first(&[Bc7Srgb, Astc6x6Srgb], FormatUse::LINEAR),
                Some(Astc6x6Srgb)
            );
        }
        assert_eq!(
            (PORTABLE_D32.precise_depth(), PORTABLE_D24.precise_depth()),
            (D32Float, D24Unorm)
        );
        let neither = Support {
            formats: PORTABLE_FORMATS,
            ..PORTABLE_D32
        };
        assert!(neither.check().is_err());
    }
}
