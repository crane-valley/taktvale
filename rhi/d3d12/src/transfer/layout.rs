use anyhow::{Context, Result, bail, ensure};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

pub(super) struct Layout {
    first: u32,
    entries: Vec<Entry>,
    staging_bytes: usize,
    packed_bytes: usize,
    used: D3D12_RANGE,
}

struct Entry {
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    staging: usize,
    packed: usize,
    pitch: usize,
    row_bytes: usize,
    row_count: usize,
}

pub(super) struct Row {
    pub staging: usize,
    pub packed: usize,
    pub bytes: usize,
}

impl Layout {
    pub(super) fn query(
        device: &ID3D12Device,
        resource: &ID3D12Resource,
        first: u32,
        count: u32,
    ) -> Result<Self> {
        // SAFETY: This is a live resource interface; GetDesc returns a value.
        let desc = unsafe { resource.GetDesc() };
        let texture = Texture::new(desc)?;
        texture.check_range(first, count)?;
        let mut footprints = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); count as usize];
        let mut rows = vec![0; count as usize];
        let mut row_sizes = vec![0; count as usize];
        let mut total = u64::MAX;
        // SAFETY: The texture and subresource range are checked, and each
        // output array owns count writable entries of its corresponding type.
        unsafe {
            device.GetCopyableFootprints(
                &desc,
                first,
                count,
                0,
                Some(footprints.as_mut_ptr()),
                Some(rows.as_mut_ptr()),
                Some(row_sizes.as_mut_ptr()),
                Some(&mut total),
            );
        }
        Self::validate(texture, first, &footprints, &rows, &row_sizes, total)
    }

    fn validate(
        texture: Texture,
        first: u32,
        footprints: &[D3D12_PLACED_SUBRESOURCE_FOOTPRINT],
        rows: &[u32],
        row_sizes: &[u64],
        total: u64,
    ) -> Result<Self> {
        let count = u32::try_from(footprints.len())?;
        texture.check_range(first, count)?;
        ensure!(
            rows.len() == footprints.len() && row_sizes.len() == footprints.len(),
            "Incomplete D3D12 copy footprints"
        );
        ensure!(
            total != u64::MAX,
            "D3D12 rejected the texture copy description"
        );
        let staging_bytes = cpu_size(total)?;
        let mut entries = Vec::with_capacity(footprints.len());
        let mut packed_bytes = 0usize;
        let mut used_end = 0usize;

        for (i, &footprint) in footprints.iter().enumerate() {
            let index = first + i as u32;
            let [width, height, depth] = texture.extent(index);
            let block = texture.block_side;
            let blocks = width.div_ceil(block);
            let block_rows = height.div_ceil(block);
            let native = footprint.Footprint;
            let expected_row_bytes = u64::from(blocks) * u64::from(texture.block_bytes);
            ensure!(
                native.Format != DXGI_FORMAT_UNKNOWN
                    && (width..=blocks * block).contains(&native.Width)
                    && (height..=block_rows * block).contains(&native.Height)
                    && native.Depth == depth
                    && rows[i] == block_rows
                    && row_sizes[i] == expected_row_bytes,
                "Inconsistent D3D12 texture copy geometry for subresource {index}"
            );
            ensure!(
                u64::from(native.RowPitch) >= expected_row_bytes
                    && native
                        .RowPitch
                        .is_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT)
                    && footprint
                        .Offset
                        .is_multiple_of(u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT)),
                "Invalid D3D12 row or subresource alignment for subresource {index}"
            );

            let staging = cpu_size(footprint.Offset)?;
            let pitch = native.RowPitch as usize;
            let row_bytes = cpu_size(expected_row_bytes)?;
            // Each volume slice uses the physical row pitch, including padding.
            let row_count = cpu_size(u64::from(block_rows) * u64::from(depth))?;
            let occupied = checked_end(pitch, row_count - 1, row_bytes)?;
            let end = staging
                .checked_add(occupied)
                .context("Staging offset overflow")?;
            ensure!(
                staging >= used_end && end <= staging_bytes,
                "Overlapping or truncated D3D12 texture copy for subresource {index}"
            );

            entries.push(Entry {
                footprint,
                staging,
                packed: packed_bytes,
                pitch,
                row_bytes,
                row_count,
            });
            packed_bytes = checked_end(row_bytes, row_count, packed_bytes)?;
            used_end = end;
        }
        let used = D3D12_RANGE {
            Begin: entries[0].staging,
            End: used_end,
        };
        Ok(Self {
            first,
            entries,
            staging_bytes,
            packed_bytes,
            used,
        })
    }

    pub(super) fn staging_bytes(&self) -> u64 {
        self.staging_bytes as u64
    }

    pub(super) fn packed_bytes(&self) -> usize {
        self.packed_bytes
    }

    pub(super) fn used_range(&self) -> D3D12_RANGE {
        self.used
    }

    pub(super) fn footprints(
        &self,
    ) -> impl Iterator<Item = (u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> + '_ {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, entry)| (self.first + i as u32, entry.footprint))
    }

    pub(super) fn rows(&self) -> impl Iterator<Item = Row> + '_ {
        self.spans(false)
    }

    pub(super) fn upload_spans(&self) -> impl Iterator<Item = Row> + '_ {
        self.spans(true)
    }

    fn spans(&self, merge_tight: bool) -> impl Iterator<Item = Row> + '_ {
        self.entries.iter().flat_map(move |entry| {
            // Validation bounded both the packed and staging extents, including
            // depth slices. Keep each placed subresource and any row gaps distinct.
            let tight = merge_tight && entry.row_count > 1 && entry.pitch == entry.row_bytes;
            let count = if tight { 1 } else { entry.row_count };
            let bytes = if tight {
                entry.row_count * entry.row_bytes
            } else {
                entry.row_bytes
            };
            (0..count).map(move |i| Row {
                staging: entry.staging + i * entry.pitch,
                packed: entry.packed + i * entry.row_bytes,
                bytes,
            })
        })
    }
}

fn checked_end(step: usize, count: usize, offset: usize) -> Result<usize> {
    step.checked_mul(count)
        .and_then(|bytes| bytes.checked_add(offset))
        .filter(|&bytes| bytes <= isize::MAX as usize)
        .context("Texture exceeds CPU address range")
}

fn cpu_size(bytes: u64) -> Result<usize> {
    ensure!(
        bytes <= isize::MAX as u64,
        "Texture exceeds CPU address range"
    );
    Ok(bytes as usize)
}

#[derive(Clone, Copy)]
struct Texture {
    width: u32,
    height: u32,
    depth: u32,
    mips: u32,
    subresources: u32,
    block_side: u32,
    block_bytes: u32,
}

impl Texture {
    fn new(desc: D3D12_RESOURCE_DESC) -> Result<Self> {
        let [depth, layers, limit] = match desc.Dimension {
            D3D12_RESOURCE_DIMENSION_TEXTURE2D => [
                1,
                u32::from(desc.DepthOrArraySize),
                D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION,
            ],
            D3D12_RESOURCE_DIMENSION_TEXTURE3D => [
                u32::from(desc.DepthOrArraySize),
                1,
                D3D12_REQ_TEXTURE3D_U_V_OR_W_DIMENSION,
            ],
            _ => bail!("Texture staging requires a 2D or 3D resource"),
        };
        ensure!(
            (1..=u64::from(limit)).contains(&desc.Width)
                && (1..=limit).contains(&desc.Height)
                && (1..=limit).contains(&depth)
                && (1..=D3D12_REQ_TEXTURE2D_ARRAY_AXIS_DIMENSION).contains(&layers),
            "Texture dimensions exceed D3D12 copy limits"
        );
        ensure!(
            desc.SampleDesc.Count == 1 && desc.SampleDesc.Quality == 0,
            "Resolve multisampled textures before staging a copy"
        );
        let width = desc.Width as u32;
        let height = desc.Height;
        let mips = u32::from(desc.MipLevels);
        ensure!(
            (1..=width.max(height).max(depth).ilog2() + 1).contains(&mips),
            "Invalid texture mip count"
        );
        let subresources = layers * mips;
        ensure!(
            subresources <= D3D12_REQ_SUBRESOURCES,
            "Texture has too many subresources"
        );

        // Only single-plane formats are allowed. Packed bytes retain the
        // texture's native channel order and compressed block encoding.
        let (block_side, block_bytes) = match desc.Format {
            DXGI_FORMAT_BC3_TYPELESS
            | DXGI_FORMAT_BC3_UNORM
            | DXGI_FORMAT_BC3_UNORM_SRGB
            | DXGI_FORMAT_BC5_TYPELESS
            | DXGI_FORMAT_BC5_UNORM
            | DXGI_FORMAT_BC5_SNORM => (4, 16),
            DXGI_FORMAT_R9G9B9E5_SHAREDEXP
            | DXGI_FORMAT_R8G8B8A8_TYPELESS
            | DXGI_FORMAT_R8G8B8A8_UNORM
            | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
            | DXGI_FORMAT_R8G8B8A8_SNORM
            | DXGI_FORMAT_B8G8R8A8_TYPELESS
            | DXGI_FORMAT_B8G8R8A8_UNORM
            | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
            | DXGI_FORMAT_D32_FLOAT
            | DXGI_FORMAT_R32_TYPELESS
            | DXGI_FORMAT_R32_FLOAT => (1, 4),
            DXGI_FORMAT_R32G32B32A32_UINT => (1, 16),
            DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => (1, 8),
            _ => bail!("Unsupported staging format {}", desc.Format.0),
        };
        Ok(Self {
            width,
            height,
            depth,
            mips,
            subresources,
            block_side,
            block_bytes,
        })
    }

    fn check_range(&self, first: u32, count: u32) -> Result<()> {
        ensure!(
            count > 0 && first < self.subresources && count <= self.subresources - first,
            "Texture subresource range starts at {first} with {count} entries for a {}-entry texture",
            self.subresources
        );
        Ok(())
    }

    fn extent(&self, subresource: u32) -> [u32; 3] {
        let mip = subresource % self.mips;
        [
            (self.width >> mip).max(1),
            (self.height >> mip).max(1),
            (self.depth >> mip).max(1),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(
        format: DXGI_FORMAT,
        extent: [u32; 3],
        offset: u64,
    ) -> D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        let [width, height, depth] = extent;
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: offset,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                Format: format,
                Width: width,
                Height: height,
                Depth: depth,
                RowPitch: 256,
            },
        }
    }

    fn desc(
        dimension: D3D12_RESOURCE_DIMENSION,
        format: DXGI_FORMAT,
        [width, height, depth]: [u16; 3],
        mips: u16,
    ) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: dimension,
            Width: u64::from(width),
            Height: u32::from(height),
            DepthOrArraySize: depth,
            MipLevels: mips,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        }
    }

    fn assert_upload_copy(layout: &Layout, count: usize) {
        let src: Vec<_> = (0..layout.packed_bytes())
            .map(|i| (i * 17 % 251) as u8)
            .collect();
        let mut expected = vec![0xfd; layout.staging_bytes() as usize];
        for row in layout.rows() {
            expected[row.staging..row.staging + row.bytes]
                .copy_from_slice(&src[row.packed..row.packed + row.bytes]);
        }

        let mut copied = vec![0xfd; expected.len()];
        let mut size = 0;
        let mut spans = 0;
        for row in layout.upload_spans() {
            assert_eq!(row.packed, size);
            copied[row.staging..row.staging + row.bytes]
                .copy_from_slice(&src[row.packed..row.packed + row.bytes]);
            size += row.bytes;
            spans += 1;
        }
        assert_eq!(size, src.len());
        assert_eq!(expected, copied);
        assert_eq!(spans, count);
    }

    #[test]
    fn upload_spans_preserve_tight_and_padded_volume_mips() -> Result<()> {
        let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let texture = Texture::new(desc(
            D3D12_RESOURCE_DIMENSION_TEXTURE3D,
            format,
            [32, 5, 3],
            2,
        ))?;
        let footprints = [
            placed(format, [32, 5, 3], 0),
            placed(format, [16, 2, 1], 4096),
        ];
        let layout = Layout::validate(texture, 0, &footprints, &[5, 2], &[256, 128], 4480)?;
        assert_eq!(layout.rows().count(), 17);
        assert_upload_copy(&layout, 3);
        Ok(())
    }

    #[test]
    fn upload_spans_keep_bc3_layers_and_partial_blocks_separate() -> Result<()> {
        let format = DXGI_FORMAT_BC3_UNORM_SRGB;
        let texture = Texture::new(desc(
            D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            format,
            [63, 13, 2],
            2,
        ))?;
        let footprints = [
            placed(format, [64, 16, 1], 0),
            placed(format, [32, 8, 1], 1024),
            placed(format, [64, 16, 1], 1536),
            placed(format, [32, 8, 1], 2560),
        ];
        let layout = Layout::validate(
            texture,
            0,
            &footprints,
            &[4, 2, 4, 2],
            &[256, 128, 256, 128],
            2944,
        )?;
        assert_eq!(layout.rows().count(), 12);
        assert_upload_copy(&layout, 6);
        Ok(())
    }

    #[test]
    fn bc3_small_mips_and_cross_layer_range() -> Result<()> {
        let format = DXGI_FORMAT_BC3_UNORM_SRGB;
        let texture = Texture::new(desc(
            D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            format,
            [7, 5, 2],
            3,
        ))?;
        let footprints = [
            placed(format, [4, 4, 1], 0),
            placed(format, [4, 4, 1], 512),
            placed(format, [8, 8, 1], 1024),
            placed(format, [4, 4, 1], 1536),
        ];
        let layout = Layout::validate(
            texture,
            1,
            &footprints,
            &[1, 1, 2, 1],
            &[16, 16, 32, 16],
            1552,
        )?;
        assert_eq!(layout.packed_bytes(), 112);
        let indices: Vec<_> = layout.footprints().map(|(index, _)| index).collect();
        assert_eq!(indices, [1, 2, 3, 4]);
        let rows: Vec<_> = layout
            .rows()
            .map(|r| (r.staging, r.packed, r.bytes))
            .collect();
        assert_eq!(
            rows,
            [
                (0, 0, 16),
                (512, 16, 16),
                (1024, 32, 32),
                (1280, 64, 32),
                (1536, 96, 16)
            ]
        );
        Ok(())
    }

    #[test]
    fn volume_slices_skip_row_padding() -> Result<()> {
        let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let texture = Texture::new(desc(
            D3D12_RESOURCE_DIMENSION_TEXTURE3D,
            format,
            [5, 3, 3],
            2,
        ))?;
        let footprints = [
            placed(format, [5, 3, 3], 0),
            placed(format, [2, 1, 1], 2560),
        ];
        let layout = Layout::validate(texture, 0, &footprints, &[3, 1], &[40, 16], 2576)?;
        assert_eq!(layout.packed_bytes(), 376);
        assert_eq!(
            layout.used_range(),
            D3D12_RANGE {
                Begin: 0,
                End: 2576
            }
        );
        let mut padded = vec![0x99; layout.staging_bytes() as usize];
        let input: Vec<_> = (0..layout.packed_bytes()).map(|i| (i % 73) as u8).collect();
        let mut output = vec![0; input.len()];
        for row in layout.rows() {
            padded[row.staging..row.staging + row.bytes]
                .copy_from_slice(&input[row.packed..row.packed + row.bytes]);
        }
        assert_eq!(&padded[40..256], &[0x99; 216]);
        assert_eq!(&padded[768..808], &input[120..160]);
        for row in layout.rows() {
            output[row.packed..row.packed + row.bytes]
                .copy_from_slice(&padded[row.staging..row.staging + row.bytes]);
        }
        assert_eq!(output, input);
        Ok(())
    }

    #[test]
    fn reject_bad_ranges_formats_and_footprints() -> Result<()> {
        let format = DXGI_FORMAT_D32_FLOAT;
        let mut resource = desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, format, [5, 3, 2], 1);
        let texture = Texture::new(resource)?;
        assert!(texture.check_range(0, 0).is_err());
        assert!(texture.check_range(1, u32::MAX).is_err());
        assert!(texture.check_range(2, 1).is_err());
        resource.SampleDesc.Count = 4;
        assert!(Texture::new(resource).is_err());
        resource.SampleDesc.Count = 1;
        resource.Format = DXGI_FORMAT_D24_UNORM_S8_UINT;
        assert!(Texture::new(resource).is_err());

        let first = placed(format, [5, 3, 1], 0);
        let second = |offset| placed(format, [5, 3, 1], offset);
        let validate = |offset, row_bytes, total| {
            Layout::validate(
                texture,
                0,
                &[first, second(offset)],
                &[3, 3],
                &[20, row_bytes],
                total,
            )
        };
        assert!(validate(1024, 20, 1556).is_ok());
        assert!(validate(1024, 20, 1555).is_err());
        assert!(validate(1024, 40, 1556).is_err());
        assert!(validate(1025, 20, 1600).is_err());
        assert!(validate(512, 20, 1600).is_err());
        assert!(validate(1024, 20, u64::MAX).is_err());
        assert!(checked_end(usize::MAX, 2, 0).is_err());
        Ok(())
    }
}
