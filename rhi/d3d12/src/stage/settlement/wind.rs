//! One device volume shared by settlement poses, views and sun casters.
use super::super::{IN_FLIGHT, Texture, transfer::TextureUpload, transition};
use anyhow::Result;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::DXGI_FORMAT_R8G8B8A8_SNORM};

pub const CELLS: usize = 32 * 8 * 32;

/// One x-fast lattice of signed normalized velocity and gust samples.
/// Advance the revision whenever the data changes, including after a seek.
#[derive(Clone, Copy, Debug)]
pub struct WindField<'a> {
    pub cells: &'a [[u8; 4]; CELLS],
    pub origin_cell: [f32; 3],
    pub revision: u64,
}

pub(in super::super) struct Wind {
    pub texture: Texture,
    staging: Vec<TextureUpload>,
    revision: Option<u64>,
    pub uploads: u64,
}

impl Wind {
    pub fn new(device: &ID3D12Device) -> Result<Self> {
        let mut desc = Texture::image(DXGI_FORMAT_R8G8B8A8_SNORM, [32, 8]);
        desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        desc.DepthOrArraySize = 32;
        let texture = Texture::new(device, desc, D3D12_RESOURCE_STATE_COPY_DEST, None)?;
        let staging = (0..IN_FLIGHT)
            .map(|_| TextureUpload::new(device, &texture.raw, 0, 1, CELLS * 4))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            texture,
            staging,
            revision: None,
            uploads: 0,
        })
    }

    pub fn update(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        i: usize,
        field: Option<WindField<'_>>,
    ) -> Result<()> {
        let rev = field.map(|v| v.revision);
        if self.uploads != 0 {
            if self.revision == rev {
                return Ok(());
            }
            transition(
                list,
                &self.texture.raw,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            );
        }
        static STILL: [[u8; 4]; CELLS] = [[0; 4]; CELLS];
        let cells = field.map_or(&STILL, |v| v.cells);
        // SAFETY: render has retired slot i. The device texture and each
        // slot's staging allocation live through the last direct-queue fence.
        unsafe { self.staging[i].record(list, cells.as_flattened())? };
        transition(
            list,
            &self.texture.raw,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        );
        self.uploads += 1;
        self.revision = rev;
        Ok(())
    }
}
