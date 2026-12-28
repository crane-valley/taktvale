//! Place each material's immutable BC planes in disjoint ranges of one heap.
use super::{Context, ManuallyDrop, Result, Slot, Texture, default_pool::optional_reserve};
use windows::Win32::Graphics::Direct3D12::*;

const ALIGNMENT: u64 = D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT as u64;

#[derive(Default)]
pub struct Placement {
    pub heaps: u32,
    pub textures: u32,
    pub bytes: u64,
}

fn layout<const N: usize>(info: [D3D12_RESOURCE_ALLOCATION_INFO; N]) -> Option<([u64; N], u64)> {
    let mut offsets = [0; N];
    let mut end = 0u64;
    for (offset, i) in offsets.iter_mut().zip(info) {
        if i.Alignment != ALIGNMENT
            || i.SizeInBytes == 0
            || !i.SizeInBytes.is_multiple_of(ALIGNMENT)
        {
            return None;
        }
        *offset = end;
        end = end.checked_add(i.SizeInBytes)?;
    }
    Some((offsets, end))
}

impl Placement {
    pub(super) fn allocate<const N: usize>(
        &mut self,
        device: &ID3D12Device,
        slot: &mut Slot,
        descs: [D3D12_RESOURCE_DESC; N],
    ) -> Result<[Texture; N]> {
        // SAFETY: All descriptions are for single-sample images on node zero.
        let info = unsafe {
            let mask = u32::from(device.GetNodeCount() > 1);
            descs
                .each_ref()
                .map(|desc| device.GetResourceAllocationInfo(mask, std::slice::from_ref(desc)))
        };
        // Fall back before any barrier or copy if the adapter requests an
        // unfamiliar layout or cannot allocate a single contiguous heap.
        if let Some((offsets, size)) = layout(info)
            && let Some(images) = optional_reserve(placed(device, descs, offsets, size))?
        {
            activate(slot, &images);
            self.heaps += 1;
            self.textures += N as u32;
            self.bytes += size;
            return Ok(images);
        }
        create(descs, |_, desc| {
            Texture::new(device, desc, D3D12_RESOURCE_STATE_COPY_DEST, None)
        })
    }
}

fn create<const N: usize>(
    descs: [D3D12_RESOURCE_DESC; N],
    mut image: impl FnMut(usize, D3D12_RESOURCE_DESC) -> Result<Texture>,
) -> Result<[Texture; N]> {
    let mut images = Vec::with_capacity(N);
    for (index, desc) in descs.into_iter().enumerate() {
        images.push(image(index, desc)?);
    }
    Ok(images.try_into().ok().expect("One texture per plane"))
}

fn placed<const N: usize>(
    device: &ID3D12Device,
    descs: [D3D12_RESOURCE_DESC; N],
    offsets: [u64; N],
    bytes: u64,
) -> Result<[Texture; N]> {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: bytes,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
            ..Default::default()
        },
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
        ..Default::default()
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: Only sampled BC textures use this exact allocation.
    unsafe { device.CreateHeap(&desc, &mut heap)? };
    let heap = heap.context("Missing material heap")?;
    create(descs, |index, desc| {
        let mut raw = None;
        // SAFETY: Each range is aligned, disjoint and sized by this device.
        // The placed resource retains its heap for its entire lifetime.
        unsafe {
            device.CreatePlacedResource(
                &heap,
                offsets[index],
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut raw,
            )?
        };
        Ok(Texture {
            raw: raw.context("Missing material plane")?,
            desc,
        })
    })
}

fn activate<const N: usize>(slot: &mut Slot, images: &[Texture; N]) {
    let mut barriers = images.each_ref().map(|image| D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Aliasing: ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER {
                pResourceBefore: ManuallyDrop::new(None),
                pResourceAfter: ManuallyDrop::new(Some(image.raw.clone())),
            }),
        },
    });
    // SAFETY: Activate each placed texture once before its first copy. The union
    // holds only an aliasing barrier. Release the temporary references after recording.
    unsafe {
        slot.list.ResourceBarrier(&barriers);
        for barrier in &mut barriers {
            let alias = &mut *barrier.Anonymous.Aliasing;
            ManuallyDrop::drop(&mut alias.pResourceAfter);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(pages: u64) -> D3D12_RESOURCE_ALLOCATION_INFO {
        D3D12_RESOURCE_ALLOCATION_INFO {
            SizeInBytes: pages * ALIGNMENT,
            Alignment: ALIGNMENT,
        }
    }

    #[test]
    fn mixed_planes_use_disjoint_device_sized_ranges() {
        assert_eq!(
            layout([span(4), span(5), span(1)]),
            Some(([0, 4 * ALIGNMENT, 9 * ALIGNMENT], 10 * ALIGNMENT))
        );
        assert_eq!(
            layout([span(3), span(7)]),
            Some(([0, 3 * ALIGNMENT], 10 * ALIGNMENT))
        );
    }

    #[test]
    fn unusual_or_overflowing_layouts_keep_committed_images() {
        for bad in [
            span(0),
            span(u64::MAX / ALIGNMENT),
            D3D12_RESOURCE_ALLOCATION_INFO {
                SizeInBytes: u64::MAX,
                ..span(1)
            },
            D3D12_RESOURCE_ALLOCATION_INFO {
                SizeInBytes: ALIGNMENT + 1,
                ..span(1)
            },
            D3D12_RESOURCE_ALLOCATION_INFO {
                Alignment: 4096,
                ..span(1)
            },
        ] {
            assert_eq!(layout([span(1), bad]), None);
        }
    }
}
