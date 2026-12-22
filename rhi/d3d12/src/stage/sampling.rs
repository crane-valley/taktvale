//! Coverage sampling for the native stage. The shadow map and presentation
//! target are always single-sampled.
use super::*;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampling {
    #[default]
    Single,
    Four,
}

impl Sampling {
    pub(super) fn count(self) -> u32 {
        match self {
            Self::Single => 1,
            Self::Four => 4,
        }
    }
    pub(super) fn check(self, d: &ID3D12Device) -> Result<()> {
        if self == Self::Single {
            return Ok(());
        }
        for format in [PHOTO, DXGI_FORMAT_D32_FLOAT] {
            let mut info = D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS {
                Format: format,
                SampleCount: self.count(),
                Flags: D3D12_MULTISAMPLE_QUALITY_LEVELS_FLAG_NONE,
                NumQualityLevels: 0,
            };
            // SAFETY: The feature tag and byte count match this writable structure.
            unsafe {
                d.CheckFeatureSupport(
                    D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS,
                    (&raw mut info).cast(),
                    std::mem::size_of_val(&info) as u32,
                )?;
            }
            ensure!(
                info.NumQualityLevels > 0,
                "4x MSAA is unavailable for {format:?}. Choose one sample"
            );
        }
        let mut caps = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
            Format: PHOTO,
            ..Default::default()
        };
        // SAFETY: The structure matches FORMAT_SUPPORT and lives through this call.
        unsafe {
            d.CheckFeatureSupport(
                D3D12_FEATURE_FORMAT_SUPPORT,
                (&raw mut caps).cast(),
                std::mem::size_of_val(&caps) as u32,
            )?;
        }
        let flags =
            D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET | D3D12_FORMAT_SUPPORT1_MULTISAMPLE_LOAD;
        ensure!(
            caps.Support1.contains(flags),
            "The stage requires multisampled sRGB loads. Choose one sample"
        );
        Ok(())
    }
}

pub(super) struct Multisample {
    pub colour: Texture,
    pub rtv: Heap,
}

impl Multisample {
    pub fn new(
        device: &ID3D12Device,
        size: [u32; 2],
        sampling: Sampling,
        background: [f32; 3],
    ) -> Result<Option<Self>> {
        if sampling == Sampling::Single {
            return Ok(None);
        }
        let mut target = Texture::image(PHOTO, size);
        target.SampleDesc.Count = sampling.count();
        target.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        let [r, g, b] = background;
        let colour = Texture::new(
            device,
            target,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            Some(&D3D12_CLEAR_VALUE {
                Format: PHOTO,
                Anonymous: D3D12_CLEAR_VALUE_0 {
                    Color: [r, g, b, 1.],
                },
            }),
        )?;
        let rtv = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1)?;
        // SAFETY: The default typed view uses the sample count of the resource.
        unsafe {
            device.CreateRenderTargetView(&colour.raw, None, rtv.cpu(0));
        }
        Ok(Some(Self { colour, rtv }))
    }

    pub fn resolve(
        &self,
        list: &ID3D12GraphicsCommandList,
        table: D3D12_GPU_DESCRIPTOR_HANDLE,
        pipeline: &ID3D12PipelineState,
        destination: D3D12_CPU_DESCRIPTOR_HANDLE,
    ) {
        transition(
            list,
            &self.colour.raw,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        );
        // SAFETY: The stage keeps the SRV and its descriptor heap alive. The
        // full-screen shader generates three vertices and uses no depth attachment.
        unsafe {
            list.SetPipelineState(pipeline);
            list.OMSetRenderTargets(1, Some(&destination), false, None);
            list.SetGraphicsRootDescriptorTable(1, table);
            list.DrawInstanced(3, 1, 0, 0);
        }
        transition(
            list,
            &self.colour.raw,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        );
    }
}
