use crate::resource::buffer;
use anyhow::{Context, Result, ensure};
use std::{mem::size_of, ptr};
use windows::Win32::Graphics::Direct3D12::*;

const CAPACITY: u32 = 32;
pub(crate) struct Stamps {
    heap: ID3D12QueryHeap,
    results: ID3D12Resource,
    count: u32,
}
impl Stamps {
    pub fn new(device: &ID3D12Device) -> Result<Self> {
        let mut heap = None;
        // SAFETY: A timestamp heap is supported for direct command lists.
        unsafe {
            device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: CAPACITY,
                    NodeMask: 0,
                },
                &mut heap,
            )?;
        }
        Ok(Self {
            heap: heap.context("No timestamp heap")?,
            results: buffer(
                device,
                8 * u64::from(CAPACITY),
                D3D12_HEAP_TYPE_READBACK,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_FLAG_NONE,
            )?,
            count: 0,
        })
    }
    pub fn mark(&mut self, list: &ID3D12GraphicsCommandList) {
        assert!(self.count < CAPACITY);
        // SAFETY: Each slot has its own heap. The index is initialized once.
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, self.count);
        }
        self.count += 1;
    }
    pub fn resolve(&self, list: &ID3D12GraphicsCommandList) {
        if self.count > 0 {
            // SAFETY: Resolve only initialized slots to a dedicated, 8-byte
            // aligned readback area large enough for the entire query heap.
            unsafe {
                list.ResolveQueryData(
                    &self.heap,
                    D3D12_QUERY_TYPE_TIMESTAMP,
                    0,
                    self.count,
                    &self.results,
                    0,
                );
            }
        }
    }
    /// # Safety
    /// The slot's submission must have completed on its direct queue.
    pub unsafe fn read(&mut self, frequency: u64) -> Result<Vec<u64>> {
        let count = std::mem::take(&mut self.count) as usize;
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut data = ptr::null_mut();
        // SAFETY: The fence covers the copy. Read only initialized timestamps,
        // then unmap without publishing any writes before reusing the slot.
        let times = unsafe {
            self.results.Map(
                0,
                Some(&D3D12_RANGE {
                    Begin: 0,
                    End: count * size_of::<u64>(),
                }),
                Some(&mut data),
            )?;
            ensure!(!data.is_null(), "Null timestamp map");
            let values = std::slice::from_raw_parts(data.cast::<u64>(), count).to_vec();
            self.results.Unmap(0, Some(&D3D12_RANGE::default()));
            values
        };
        times
            .windows(2)
            .map(|pair| {
                let dt = pair[1]
                    .checked_sub(pair[0])
                    .context("Non-monotonic D3D12 timestamp")?;
                Ok(u64::try_from(
                    (u128::from(dt) * 1_000_000_000) / u128::from(frequency),
                )?)
            })
            .collect()
    }
}
