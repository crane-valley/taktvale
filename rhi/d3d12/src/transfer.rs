//! Texture copies on a node-zero direct command list. The caller owns barriers,
//! queue submission, and resource lifetime through the completion fence.

mod layout;
#[cfg(feature = "forest")]
mod staging;
#[cfg(feature = "forest")]
pub(crate) use staging::{MaterialStaging, StagingStats};

use std::{ffi::c_void, mem::ManuallyDrop, ptr};

use anyhow::{Context, Result, ensure};
use layout::Layout;
use windows::Win32::Graphics::Direct3D12::*;

/// Record a copy into COPY_DEST subresources. Keep the returned upload buffer
/// and the destination alive until the submitted command list completes.
pub(crate) fn upload(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    dest: &ID3D12Resource,
    first: u32,
    count: u32,
    packed: &[u8],
) -> Result<ID3D12Resource> {
    TextureUpload::new(device, dest, first, count, packed.len())?.record_once(list, packed)
}

pub(crate) struct TextureUpload {
    dest: ID3D12Resource,
    layout: Layout,
    buffer: ID3D12Resource,
}

impl TextureUpload {
    #[cfg(feature = "forest")]
    pub(crate) fn destination(&self) -> &ID3D12Resource {
        &self.dest
    }

    pub(crate) fn new(
        device: &ID3D12Device,
        dest: &ID3D12Resource,
        first: u32,
        count: u32,
        bytes: usize,
    ) -> Result<Self> {
        Self::with_buffer(device, dest, first, count, bytes, |_| None)
    }

    fn with_buffer(
        device: &ID3D12Device,
        dest: &ID3D12Resource,
        first: u32,
        count: u32,
        bytes: usize,
        take: impl FnOnce(u64) -> Option<ID3D12Resource>,
    ) -> Result<Self> {
        let layout = Layout::query(device, dest, first, count)?;
        ensure!(
            bytes == layout.packed_bytes(),
            "Texture upload needs {} packed bytes, got {}",
            layout.packed_bytes(),
            bytes
        );
        let buffer = match take(layout.staging_bytes()) {
            Some(buffer) => buffer,
            None => staging_buffer(
                device,
                &layout,
                D3D12_HEAP_TYPE_UPLOAD,
                D3D12_RESOURCE_STATE_GENERIC_READ,
            )?,
        };
        Ok(Self {
            dest: dest.clone(),
            layout,
            buffer,
        })
    }

    fn record_once(
        mut self,
        list: &ID3D12GraphicsCommandList,
        packed: &[u8],
    ) -> Result<ID3D12Resource> {
        // SAFETY: Both callers supply a fresh allocation or remove one from
        // the same device's retired batch. The caller holds it until completion.
        unsafe { self.record(list, packed)? };
        Ok(self.buffer)
    }

    /// # Safety
    /// Every previous copy from this allocation must have retired. Keep both
    /// resources alive through execution of the new copy.
    pub(crate) unsafe fn record(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        packed: &[u8],
    ) -> Result<()> {
        let Self {
            buffer,
            layout,
            dest,
        } = self;
        ensure!(
            packed.len() == layout.packed_bytes(),
            "Texture upload size changed"
        );
        {
            let mapped = Mapping::new(buffer, D3D12_RANGE::default(), layout.used_range())?;
            for row in layout.upload_spans() {
                // SAFETY: Layout bounded this span inside the mapped upload
                // buffer and the checked packed slice. The allocations are distinct.
                unsafe {
                    ptr::copy_nonoverlapping(
                        packed.as_ptr().add(row.packed),
                        mapped.data.add(row.staging),
                        row.bytes,
                    );
                }
            }
        }
        let mut placed = CopyLocation::buffer(buffer);
        let mut texture = CopyLocation::texture(dest);
        for (index, footprint) in layout.footprints() {
            placed.set_footprint(footprint);
            texture.set_index(index);
            copy(list, &texture, &placed);
        }
        Ok(())
    }
}

/// Record a copy from COPY_SOURCE subresources. Keep the source and returned
/// readback alive until the submitted command list completes.
pub(crate) fn readback(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    source: &ID3D12Resource,
    first: u32,
    count: u32,
) -> Result<Readback> {
    let layout = Layout::query(device, source, first, count)?;
    let buffer = staging_buffer(
        device,
        &layout,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;
    let mut placed = CopyLocation::buffer(&buffer);
    let mut texture = CopyLocation::texture(source);
    for (index, footprint) in layout.footprints() {
        placed.set_footprint(footprint);
        texture.set_index(index);
        copy(list, &placed, &texture);
    }
    Ok(Readback { layout, buffer })
}

pub(crate) struct Readback {
    layout: Layout,
    buffer: ID3D12Resource,
}

impl Readback {
    /// Read tightly packed native-format bytes in D3D12 subresource order.
    ///
    /// # Safety
    /// The caller must observe successful completion of the recorded GPU copy
    /// through its queue fence before reading the mapped buffer.
    pub(crate) unsafe fn packed(&self) -> Result<Vec<u8>> {
        let mut packed = Vec::new();
        packed
            .try_reserve_exact(self.layout.packed_bytes())
            .context("Allocating packed texture readback")?;
        packed.resize(self.layout.packed_bytes(), 0);
        let mapped = Mapping::new(
            &self.buffer,
            self.layout.used_range(),
            D3D12_RANGE::default(),
        )?;
        for row in self.layout.rows() {
            // SAFETY: The caller synchronized the GPU write. Layout bounded
            // this initialized row and the disjoint packed allocation.
            unsafe {
                ptr::copy_nonoverlapping(
                    mapped.data.add(row.staging),
                    packed.as_mut_ptr().add(row.packed),
                    row.bytes,
                );
            }
        }
        Ok(packed)
    }
}

fn staging_buffer(
    device: &ID3D12Device,
    layout: &Layout,
    heap: D3D12_HEAP_TYPE,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource> {
    crate::resource::buffer(
        device,
        layout.staging_bytes(),
        heap,
        state,
        D3D12_RESOURCE_FLAG_NONE,
    )
    .context("Creating D3D12 texture staging buffer")
}

struct Mapping<'a> {
    resource: &'a ID3D12Resource,
    data: *mut u8,
    written: D3D12_RANGE,
}

impl<'a> Mapping<'a> {
    fn new(resource: &'a ID3D12Resource, read: D3D12_RANGE, written: D3D12_RANGE) -> Result<Self> {
        let mut data: *mut c_void = ptr::null_mut();
        // SAFETY: The resource is a CPU-visible staging buffer and subresource
        // zero is its only subresource. read is within the queried buffer size.
        unsafe { resource.Map(0, Some(&read), Some(&mut data)) }
            .context("Mapping D3D12 texture staging buffer")?;
        let mapped = Self {
            resource,
            data: data.cast(),
            written,
        };
        ensure!(
            !mapped.data.is_null(),
            "D3D12 returned a null staging pointer"
        );
        Ok(mapped)
    }
}

impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        // SAFETY: This guards one successful Map of subresource zero. The
        // range describes the written bounds, or is empty for a read mapping.
        unsafe { self.resource.Unmap(0, Some(&self.written)) };
    }
}

struct CopyLocation(D3D12_TEXTURE_COPY_LOCATION);

impl CopyLocation {
    fn buffer(resource: &ID3D12Resource) -> Self {
        Self(D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(resource.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(),
            },
        })
    }

    fn texture(resource: &ID3D12Resource) -> Self {
        Self(D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(resource.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        })
    }

    fn set_footprint(&mut self, footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT) {
        self.0.Anonymous.PlacedFootprint = footprint;
    }

    fn set_index(&mut self, index: u32) {
        self.0.Anonymous.SubresourceIndex = index;
    }
}

impl Drop for CopyLocation {
    fn drop(&mut self) {
        // SAFETY: Both constructors put one owned COM reference in this field.
        // The wrapper cannot be cloned and drops it exactly once.
        unsafe { ManuallyDrop::drop(&mut self.0.pResource) };
    }
}

fn copy(list: &ID3D12GraphicsCommandList, dest: &CopyLocation, source: &CopyLocation) {
    // SAFETY: Both locations contain live references and the queried footprint
    // matches the texture subresource. The caller owns the list, the copy
    // states and keeping the resources alive until GPU completion.
    unsafe { list.CopyTextureRegion(&dest.0, 0, 0, 0, &source.0, None) };
}

/// Read the initialized range of a dedicated readback buffer.
///
/// # Safety
/// The GPU must have completed writing all bytes in this range.
#[cfg(any(feature = "compat-probe", feature = "stage"))]
pub(crate) unsafe fn packed_buffer(buffer: &ID3D12Resource, len: usize) -> Result<Vec<u8>> {
    let range = D3D12_RANGE { Begin: 0, End: len };
    let mapped = Mapping::new(buffer, range, D3D12_RANGE::default())?;
    // SAFETY: The caller synchronized every byte of this newly mapped range.
    Ok(unsafe { std::slice::from_raw_parts(mapped.data, len) }.to_vec())
}
