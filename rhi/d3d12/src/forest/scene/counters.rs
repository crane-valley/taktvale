//! One direct command-list recording of indexed-draw pipeline statistics.
use crate::resource::buffer;
use anyhow::{Context, Result, ensure};
use std::{
    cell::{Cell, RefCell},
    mem::{offset_of, size_of},
    ptr,
};
use windows::{Win32::Graphics::Direct3D12::*, core::Interface};

const MAX_DRAWS: usize = 65_536;
const STAT_BYTES: usize = size_of::<D3D12_QUERY_DATA_PIPELINE_STATISTICS>();
const TICK_BYTES: usize = size_of::<u64>();
const _: () = assert!(STAT_BYTES == 11 * TICK_BYTES);

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Sample {
    pub(super) ia_vertices: u64,
    pub(super) ia_primitives: u64,
    pub(super) vs_invocations: u64,
    pub(super) clipped_primitives: u64,
    pub(super) ps_invocations: u64,
    pub(super) ns: u64,
}

pub(super) struct Counters {
    layout: Layout,
    heaps: Option<Heaps>,
    list: RefCell<Option<ID3D12GraphicsCommandList>>,
    recorded: Cell<u32>,
    phase: Cell<Phase>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Ready,
    Drawing,
    Resolved,
}

struct Heaps {
    stats: ID3D12QueryHeap,
    ticks: ID3D12QueryHeap,
    results: ID3D12Resource,
}

#[derive(Clone, Copy)]
struct Layout {
    draws: u32,
    tick_count: u32,
    tick_offset: usize,
    bytes: usize,
}

impl Layout {
    fn new(draw_count: usize) -> Result<Self> {
        ensure!(draw_count <= MAX_DRAWS, "Too many indexed draw diagnostics");
        let draws = u32::try_from(draw_count)?;
        let tick_count = draws
            .checked_mul(2)
            .context("Draw timestamp count overflow")?;
        let tick_offset = draw_count
            .checked_mul(STAT_BYTES)
            .context("Draw statistics size overflow")?;
        let ticks = usize::try_from(tick_count)?
            .checked_mul(TICK_BYTES)
            .context("Draw timestamp size overflow")?;
        let bytes = tick_offset
            .checked_add(ticks)
            .context("Draw readback size overflow")?;
        Ok(Self {
            draws,
            tick_count,
            tick_offset,
            bytes,
        })
    }

    fn decode(self, data: &[u8], frequency: u64) -> Result<Vec<Sample>> {
        ensure!(
            data.len() == self.bytes,
            "Wrong indexed draw readback length"
        );
        ensure!(frequency > 0, "Invalid D3D12 timestamp frequency");
        let (stats, ticks) = data.split_at(self.tick_offset);
        stats
            .as_chunks::<STAT_BYTES>()
            .0
            .iter()
            .zip(ticks.as_chunks::<{ 2 * TICK_BYTES }>().0)
            .map(|(stats, ticks)| {
                let duration = word(ticks, TICK_BYTES)
                    .checked_sub(word(ticks, 0))
                    .context("Non-monotonic indexed draw timestamps")?;
                let ns =
                    u64::try_from(u128::from(duration) * 1_000_000_000 / u128::from(frequency))
                        .context("Indexed draw duration overflow")?;
                Ok(Sample {
                    ia_vertices: word(
                        stats,
                        offset_of!(D3D12_QUERY_DATA_PIPELINE_STATISTICS, IAVertices),
                    ),
                    ia_primitives: word(
                        stats,
                        offset_of!(D3D12_QUERY_DATA_PIPELINE_STATISTICS, IAPrimitives),
                    ),
                    vs_invocations: word(
                        stats,
                        offset_of!(D3D12_QUERY_DATA_PIPELINE_STATISTICS, VSInvocations),
                    ),
                    clipped_primitives: word(
                        stats,
                        offset_of!(D3D12_QUERY_DATA_PIPELINE_STATISTICS, CPrimitives),
                    ),
                    ps_invocations: word(
                        stats,
                        offset_of!(D3D12_QUERY_DATA_PIPELINE_STATISTICS, PSInvocations),
                    ),
                    ns,
                })
            })
            .collect()
    }
}

fn word(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(data[offset..][..TICK_BYTES].try_into().unwrap())
}

impl Counters {
    pub(super) fn new(device: &ID3D12Device, draw_count: usize) -> Result<Self> {
        let layout = Layout::new(draw_count)?;
        let heaps = if layout.draws == 0 {
            None
        } else {
            Some(Heaps {
                stats: heap(
                    device,
                    D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS,
                    layout.draws,
                )?,
                ticks: heap(device, D3D12_QUERY_HEAP_TYPE_TIMESTAMP, layout.tick_count)?,
                results: buffer(
                    device,
                    u64::try_from(layout.bytes)?,
                    D3D12_HEAP_TYPE_READBACK,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_FLAG_NONE,
                )?,
            })
        };
        Ok(Self {
            layout,
            heaps,
            list: RefCell::new(None),
            recorded: Cell::new(0),
            phase: Cell::new(Phase::Ready),
        })
    }

    /// Record immediately before one indexed draw on the same open direct
    /// list. The caller owns command recording and excludes other statistics
    /// scopes. A mismatched call sequence is a programmer error.
    pub(super) fn begin(&self, list: &ID3D12GraphicsCommandList) {
        let draw = self.recorded.get();
        assert_eq!(
            self.phase.get(),
            Phase::Ready,
            "Draw diagnostics already active or resolved"
        );
        assert!(
            draw < self.layout.draws,
            "Indexed draw diagnostics capacity exceeded"
        );
        {
            let mut owner = self.list.borrow_mut();
            match owner.as_ref() {
                Some(known) => assert_eq!(
                    known.as_raw(),
                    list.as_raw(),
                    "Indexed draw command list changed"
                ),
                None => *owner = Some(list.clone()),
            }
        }
        let heaps = self.heaps.as_ref().expect("Nonempty draw counter heaps");
        // SAFETY: The direct list belongs to this recording. This is the next
        // unused statistics query and its first in-bounds timestamp.
        unsafe {
            list.BeginQuery(&heaps.stats, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, draw);
            list.EndQuery(&heaps.ticks, D3D12_QUERY_TYPE_TIMESTAMP, 2 * draw);
        }
        self.phase.set(Phase::Drawing);
    }

    /// Record immediately after the indexed draw.
    pub(super) fn end(&self, list: &ID3D12GraphicsCommandList) {
        assert_eq!(
            self.phase.get(),
            Phase::Drawing,
            "No open indexed draw diagnostic"
        );
        assert!(self.matches_list(list), "Indexed draw command list changed");
        let draw = self.recorded.get();
        let heaps = self.heaps.as_ref().expect("Nonempty draw counter heaps");
        // SAFETY: The same direct list started this statistics query, and the
        // second timestamp for this draw is inside its reserved pair.
        unsafe {
            list.EndQuery(&heaps.ticks, D3D12_QUERY_TYPE_TIMESTAMP, 2 * draw + 1);
            list.EndQuery(&heaps.stats, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, draw);
        }
        self.recorded.set(draw + 1);
        self.phase.set(Phase::Ready);
    }

    pub(super) fn resolve(&self, list: &ID3D12GraphicsCommandList) -> Result<()> {
        ensure!(
            self.phase.get() == Phase::Ready,
            "Indexed draw diagnostics are open or resolved"
        );
        ensure!(
            self.recorded.get() == self.layout.draws,
            "Incomplete indexed draw diagnostics"
        );
        if let Some(heaps) = &self.heaps {
            ensure!(self.matches_list(list), "Indexed draw command list changed");
            // SAFETY: All queries are initialized and ended on this list. Both
            // results are contiguous and disjoint at eight-byte offsets.
            unsafe {
                list.ResolveQueryData(
                    &heaps.stats,
                    D3D12_QUERY_TYPE_PIPELINE_STATISTICS,
                    0,
                    self.layout.draws,
                    &heaps.results,
                    0,
                );
                list.ResolveQueryData(
                    &heaps.ticks,
                    D3D12_QUERY_TYPE_TIMESTAMP,
                    0,
                    self.layout.tick_count,
                    &heaps.results,
                    self.layout.tick_offset as u64,
                );
            }
        }
        self.phase.set(Phase::Resolved);
        Ok(())
    }

    /// # Safety
    /// The direct queue fence following this resolve must have completed.
    /// The caller must keep the query heaps and results alive through that fence.
    pub(super) unsafe fn read(&self, frequency: u64) -> Result<Vec<Sample>> {
        ensure!(
            self.phase.get() == Phase::Resolved,
            "Indexed draw diagnostics were not resolved"
        );
        let Some(heaps) = &self.heaps else {
            return Ok(Vec::new());
        };
        let mut data = ptr::null_mut();
        // SAFETY: The caller waited for the list and the range covers exactly
        // this readback allocation. The guard unmaps even on decoding errors.
        unsafe {
            heaps.results.Map(
                0,
                Some(&D3D12_RANGE {
                    Begin: 0,
                    End: self.layout.bytes,
                }),
                Some(&mut data),
            )?;
        }
        let _map = Mapped(&heaps.results);
        ensure!(!data.is_null(), "Null indexed draw readback map");
        // SAFETY: Both completed resolves initialized the contiguous interval.
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), self.layout.bytes) };
        self.layout.decode(bytes, frequency)
    }

    fn matches_list(&self, list: &ID3D12GraphicsCommandList) -> bool {
        self.list
            .borrow()
            .as_ref()
            .is_some_and(|owner| owner.as_raw() == list.as_raw())
    }
}

struct Mapped<'a>(&'a ID3D12Resource);

impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        // SAFETY: This guard represents one successful Map and no CPU writes.
        unsafe { self.0.Unmap(0, Some(&D3D12_RANGE::default())) };
    }
}

fn heap(device: &ID3D12Device, kind: D3D12_QUERY_HEAP_TYPE, count: u32) -> Result<ID3D12QueryHeap> {
    let mut heap = None;
    // SAFETY: The live descriptors and output match a node-zero direct list.
    unsafe {
        device.CreateQueryHeap(
            &D3D12_QUERY_HEAP_DESC {
                Type: kind,
                Count: count,
                NodeMask: 0,
            },
            &mut heap,
        )?;
    }
    heap.context("Missing indexed draw query heap")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_aligned_layout() -> Result<()> {
        assert_eq!(Layout::new(0)?.bytes, 0);
        let max = Layout::new(MAX_DRAWS)?;
        assert_eq!(max.tick_count, 131_072);
        assert_eq!(max.tick_offset % 8, 0);
        assert_eq!(max.bytes, MAX_DRAWS * (STAT_BYTES + 16));
        assert!(Layout::new(MAX_DRAWS + 1).is_err());
        assert!(Layout::new(usize::MAX).is_err());
        Ok(())
    }

    #[test]
    fn decodes_contiguous_samples_and_rejects_bad_ticks() -> Result<()> {
        let layout = Layout::new(2)?;
        let mut data: Vec<u8> = (0u64..22).flat_map(u64::to_le_bytes).collect();
        data.extend([3u64, 5, 6, 12].into_iter().flat_map(u64::to_le_bytes));
        let samples = layout.decode(&data, 1_000)?;
        assert_eq!(
            samples[0],
            Sample {
                ia_vertices: 0,
                ia_primitives: 1,
                vs_invocations: 2,
                clipped_primitives: 6,
                ps_invocations: 7,
                ns: 2_000_000,
            }
        );
        assert_eq!(
            samples[1],
            Sample {
                ia_vertices: 11,
                ia_primitives: 12,
                vs_invocations: 13,
                clipped_primitives: 17,
                ps_invocations: 18,
                ns: 6_000_000,
            }
        );
        assert!(layout.decode(&data, 0).is_err());
        assert!(layout.decode(&data[..data.len() - 1], 1).is_err());
        data[layout.tick_offset..][..8].copy_from_slice(&9u64.to_le_bytes());
        assert!(layout.decode(&data, 1).is_err());
        data[layout.tick_offset..][..8].copy_from_slice(&0u64.to_le_bytes());
        data[layout.tick_offset + 8..][..8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(layout.decode(&data, 1).is_err());
        Ok(())
    }
}
