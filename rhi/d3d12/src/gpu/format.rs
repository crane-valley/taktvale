use taktvale_gpu::Format;
use windows::Win32::Graphics::Dxgi::Common::*;

/// The formats one contract format needs: memory, sampled view, attachment view
/// and a copy to or from a buffer.
#[derive(Clone, Copy, Debug)]
pub struct Formats {
    pub memory: DXGI_FORMAT,
    pub sampled: DXGI_FORMAT,
    pub target: DXGI_FORMAT,
    pub copied: DXGI_FORMAT,
    pub planes: u32,
}

pub fn formats(format: Format) -> Option<Formats> {
    let [memory, sampled, target, copied] = match format {
        Format::D16Unorm => [
            DXGI_FORMAT_R16_TYPELESS,
            DXGI_FORMAT_R16_UNORM,
            DXGI_FORMAT_D16_UNORM,
            DXGI_FORMAT_R16_TYPELESS,
        ],
        Format::D24Unorm => [
            DXGI_FORMAT_R24G8_TYPELESS,
            DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
            DXGI_FORMAT_D24_UNORM_S8_UINT,
            DXGI_FORMAT_R32_TYPELESS,
        ],
        Format::D32Float => [
            DXGI_FORMAT_R32_TYPELESS,
            DXGI_FORMAT_R32_FLOAT,
            DXGI_FORMAT_D32_FLOAT,
            DXGI_FORMAT_R32_TYPELESS,
        ],
        other => [plain(other)?; 4],
    };
    Some(Formats {
        memory,
        sampled,
        target,
        copied,
        planes: if format == Format::D24Unorm { 2 } else { 1 },
    })
}

fn plain(format: Format) -> Option<DXGI_FORMAT> {
    use Format::*;
    Some(match format {
        R8Unorm => DXGI_FORMAT_R8_UNORM,
        R8Snorm => DXGI_FORMAT_R8_SNORM,
        R8Uint => DXGI_FORMAT_R8_UINT,
        R8Sint => DXGI_FORMAT_R8_SINT,
        Rg8Unorm => DXGI_FORMAT_R8G8_UNORM,
        Rg8Snorm => DXGI_FORMAT_R8G8_SNORM,
        Rg8Uint => DXGI_FORMAT_R8G8_UINT,
        Rg8Sint => DXGI_FORMAT_R8G8_SINT,
        Rgba8Unorm => DXGI_FORMAT_R8G8B8A8_UNORM,
        Rgba8Srgb => DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
        Rgba8Snorm => DXGI_FORMAT_R8G8B8A8_SNORM,
        Rgba8Uint => DXGI_FORMAT_R8G8B8A8_UINT,
        Rgba8Sint => DXGI_FORMAT_R8G8B8A8_SINT,
        Bgra8Unorm => DXGI_FORMAT_B8G8R8A8_UNORM,
        Bgra8Srgb => DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
        B5g6r5Unorm => DXGI_FORMAT_B5G6R5_UNORM,
        Bgr5a1Unorm => DXGI_FORMAT_B5G5R5A1_UNORM,
        Rgb10a2Unorm => DXGI_FORMAT_R10G10B10A2_UNORM,
        Rgb10a2Uint => DXGI_FORMAT_R10G10B10A2_UINT,
        Rg11b10Float => DXGI_FORMAT_R11G11B10_FLOAT,
        Rgb9e5Float => DXGI_FORMAT_R9G9B9E5_SHAREDEXP,
        R16Unorm => DXGI_FORMAT_R16_UNORM,
        R16Snorm => DXGI_FORMAT_R16_SNORM,
        R16Uint => DXGI_FORMAT_R16_UINT,
        R16Sint => DXGI_FORMAT_R16_SINT,
        R16Float => DXGI_FORMAT_R16_FLOAT,
        Rg16Unorm => DXGI_FORMAT_R16G16_UNORM,
        Rg16Snorm => DXGI_FORMAT_R16G16_SNORM,
        Rg16Uint => DXGI_FORMAT_R16G16_UINT,
        Rg16Sint => DXGI_FORMAT_R16G16_SINT,
        Rg16Float => DXGI_FORMAT_R16G16_FLOAT,
        Rgba16Unorm => DXGI_FORMAT_R16G16B16A16_UNORM,
        Rgba16Snorm => DXGI_FORMAT_R16G16B16A16_SNORM,
        Rgba16Uint => DXGI_FORMAT_R16G16B16A16_UINT,
        Rgba16Sint => DXGI_FORMAT_R16G16B16A16_SINT,
        Rgba16Float => DXGI_FORMAT_R16G16B16A16_FLOAT,
        R32Uint => DXGI_FORMAT_R32_UINT,
        R32Sint => DXGI_FORMAT_R32_SINT,
        R32Float => DXGI_FORMAT_R32_FLOAT,
        Rg32Uint => DXGI_FORMAT_R32G32_UINT,
        Rg32Sint => DXGI_FORMAT_R32G32_SINT,
        Rg32Float => DXGI_FORMAT_R32G32_FLOAT,
        Rgba32Uint => DXGI_FORMAT_R32G32B32A32_UINT,
        Rgba32Sint => DXGI_FORMAT_R32G32B32A32_SINT,
        Rgba32Float => DXGI_FORMAT_R32G32B32A32_FLOAT,
        Bc1Unorm => DXGI_FORMAT_BC1_UNORM,
        Bc1Srgb => DXGI_FORMAT_BC1_UNORM_SRGB,
        Bc3Unorm => DXGI_FORMAT_BC3_UNORM,
        Bc3Srgb => DXGI_FORMAT_BC3_UNORM_SRGB,
        Bc4Unorm => DXGI_FORMAT_BC4_UNORM,
        Bc4Snorm => DXGI_FORMAT_BC4_SNORM,
        Bc5Unorm => DXGI_FORMAT_BC5_UNORM,
        Bc5Snorm => DXGI_FORMAT_BC5_SNORM,
        Bc6hUfloat => DXGI_FORMAT_BC6H_UF16,
        Bc6hSfloat => DXGI_FORMAT_BC6H_SF16,
        Bc7Unorm => DXGI_FORMAT_BC7_UNORM,
        Bc7Srgb => DXGI_FORMAT_BC7_UNORM_SRGB,
        _ => return None,
    })
}
