use ash::vk;
use taktvale_gpu::{Format, FormatClass, VertexFormat};

pub fn format(f: Format) -> vk::Format {
    use Format::*;
    use vk::Format as F;
    match f {
        R8Unorm => F::R8_UNORM,
        R8Snorm => F::R8_SNORM,
        R8Uint => F::R8_UINT,
        R8Sint => F::R8_SINT,
        Rg8Unorm => F::R8G8_UNORM,
        Rg8Snorm => F::R8G8_SNORM,
        Rg8Uint => F::R8G8_UINT,
        Rg8Sint => F::R8G8_SINT,
        Rgba8Unorm => F::R8G8B8A8_UNORM,
        Rgba8Srgb => F::R8G8B8A8_SRGB,
        Rgba8Snorm => F::R8G8B8A8_SNORM,
        Rgba8Uint => F::R8G8B8A8_UINT,
        Rgba8Sint => F::R8G8B8A8_SINT,
        Bgra8Unorm => F::B8G8R8A8_UNORM,
        Bgra8Srgb => F::B8G8R8A8_SRGB,
        B5g6r5Unorm => F::R5G6B5_UNORM_PACK16,
        Bgr5a1Unorm => F::A1R5G5B5_UNORM_PACK16,
        Rgb10a2Unorm => F::A2B10G10R10_UNORM_PACK32,
        Rgb10a2Uint => F::A2B10G10R10_UINT_PACK32,
        Rg11b10Float => F::B10G11R11_UFLOAT_PACK32,
        Rgb9e5Float => F::E5B9G9R9_UFLOAT_PACK32,
        R16Unorm => F::R16_UNORM,
        R16Snorm => F::R16_SNORM,
        R16Uint => F::R16_UINT,
        R16Sint => F::R16_SINT,
        R16Float => F::R16_SFLOAT,
        Rg16Unorm => F::R16G16_UNORM,
        Rg16Snorm => F::R16G16_SNORM,
        Rg16Uint => F::R16G16_UINT,
        Rg16Sint => F::R16G16_SINT,
        Rg16Float => F::R16G16_SFLOAT,
        Rgba16Unorm => F::R16G16B16A16_UNORM,
        Rgba16Snorm => F::R16G16B16A16_SNORM,
        Rgba16Uint => F::R16G16B16A16_UINT,
        Rgba16Sint => F::R16G16B16A16_SINT,
        Rgba16Float => F::R16G16B16A16_SFLOAT,
        R32Uint => F::R32_UINT,
        R32Sint => F::R32_SINT,
        R32Float => F::R32_SFLOAT,
        Rg32Uint => F::R32G32_UINT,
        Rg32Sint => F::R32G32_SINT,
        Rg32Float => F::R32G32_SFLOAT,
        Rgba32Uint => F::R32G32B32A32_UINT,
        Rgba32Sint => F::R32G32B32A32_SINT,
        Rgba32Float => F::R32G32B32A32_SFLOAT,
        D16Unorm => F::D16_UNORM,
        D24Unorm => F::X8_D24_UNORM_PACK32,
        D32Float => F::D32_SFLOAT,
        Bc1Unorm => F::BC1_RGBA_UNORM_BLOCK,
        Bc1Srgb => F::BC1_RGBA_SRGB_BLOCK,
        Bc3Unorm => F::BC3_UNORM_BLOCK,
        Bc3Srgb => F::BC3_SRGB_BLOCK,
        Bc4Unorm => F::BC4_UNORM_BLOCK,
        Bc4Snorm => F::BC4_SNORM_BLOCK,
        Bc5Unorm => F::BC5_UNORM_BLOCK,
        Bc5Snorm => F::BC5_SNORM_BLOCK,
        Bc6hUfloat => F::BC6H_UFLOAT_BLOCK,
        Bc6hSfloat => F::BC6H_SFLOAT_BLOCK,
        Bc7Unorm => F::BC7_UNORM_BLOCK,
        Bc7Srgb => F::BC7_SRGB_BLOCK,
        Astc4x4Unorm => F::ASTC_4X4_UNORM_BLOCK,
        Astc4x4Srgb => F::ASTC_4X4_SRGB_BLOCK,
        Astc5x4Unorm => F::ASTC_5X4_UNORM_BLOCK,
        Astc5x4Srgb => F::ASTC_5X4_SRGB_BLOCK,
        Astc5x5Unorm => F::ASTC_5X5_UNORM_BLOCK,
        Astc5x5Srgb => F::ASTC_5X5_SRGB_BLOCK,
        Astc6x5Unorm => F::ASTC_6X5_UNORM_BLOCK,
        Astc6x5Srgb => F::ASTC_6X5_SRGB_BLOCK,
        Astc6x6Unorm => F::ASTC_6X6_UNORM_BLOCK,
        Astc6x6Srgb => F::ASTC_6X6_SRGB_BLOCK,
        Astc8x5Unorm => F::ASTC_8X5_UNORM_BLOCK,
        Astc8x5Srgb => F::ASTC_8X5_SRGB_BLOCK,
        Astc8x6Unorm => F::ASTC_8X6_UNORM_BLOCK,
        Astc8x6Srgb => F::ASTC_8X6_SRGB_BLOCK,
        Astc8x8Unorm => F::ASTC_8X8_UNORM_BLOCK,
        Astc8x8Srgb => F::ASTC_8X8_SRGB_BLOCK,
        Astc10x5Unorm => F::ASTC_10X5_UNORM_BLOCK,
        Astc10x5Srgb => F::ASTC_10X5_SRGB_BLOCK,
        Astc10x6Unorm => F::ASTC_10X6_UNORM_BLOCK,
        Astc10x6Srgb => F::ASTC_10X6_SRGB_BLOCK,
        Astc10x8Unorm => F::ASTC_10X8_UNORM_BLOCK,
        Astc10x8Srgb => F::ASTC_10X8_SRGB_BLOCK,
        Astc10x10Unorm => F::ASTC_10X10_UNORM_BLOCK,
        Astc10x10Srgb => F::ASTC_10X10_SRGB_BLOCK,
        Astc12x10Unorm => F::ASTC_12X10_UNORM_BLOCK,
        Astc12x10Srgb => F::ASTC_12X10_SRGB_BLOCK,
        Astc12x12Unorm => F::ASTC_12X12_UNORM_BLOCK,
        Astc12x12Srgb => F::ASTC_12X12_SRGB_BLOCK,
    }
}

pub fn clear_value(f: Format, c: [f32; 4]) -> vk::ClearColorValue {
    match f.class() {
        FormatClass::Uint => vk::ClearColorValue {
            uint32: c.map(|v| v as u32),
        },
        FormatClass::Sint => vk::ClearColorValue {
            int32: c.map(|v| v as i32),
        },
        FormatClass::Float | FormatClass::Depth => vk::ClearColorValue { float32: c },
    }
}

pub fn attribute(f: VertexFormat) -> vk::Format {
    use vk::Format as F;
    match f {
        VertexFormat::F32 => F::R32_SFLOAT,
        VertexFormat::F32x2 => F::R32G32_SFLOAT,
        VertexFormat::F32x3 => F::R32G32B32_SFLOAT,
        VertexFormat::F32x4 => F::R32G32B32A32_SFLOAT,
        VertexFormat::U32 => F::R32_UINT,
        VertexFormat::U8x4 => F::R8G8B8A8_UINT,
        VertexFormat::Unorm8x4 => F::R8G8B8A8_UNORM,
        VertexFormat::Snorm8x4 => F::R8G8B8A8_SNORM,
        VertexFormat::Snorm16x4 => F::R16G16B16A16_SNORM,
    }
}

pub fn aspect(f: Format) -> vk::ImageAspectFlags {
    if f.is_depth() {
        vk::ImageAspectFlags::DEPTH
    } else {
        vk::ImageAspectFlags::COLOR
    }
}

/// What SPIR-V writes without `StorageImageExtendedFormats`.
pub fn plain_storage(f: Format) -> bool {
    use Format::*;
    matches!(
        f,
        Rgba8Unorm
            | Rgba8Snorm
            | Rgba8Uint
            | Rgba8Sint
            | Rgba16Uint
            | Rgba16Sint
            | Rgba16Float
            | R32Uint
            | R32Sint
            | R32Float
            | Rgba32Uint
            | Rgba32Sint
            | Rgba32Float
    )
}
