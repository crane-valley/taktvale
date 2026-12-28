//! Optional DEFAULT storage for mesh pages arriving after scene warmup.
use crate::{
    IN_FLIGHT,
    forest::objects::MeshDestination,
    resource::{buffer, transition},
};
use anyhow::Result;
use serde_json::{Value, json};
use std::ops::Range;
use windows::Win32::{Foundation::E_OUTOFMEMORY, Graphics::Direct3D12::*};

pub(super) const ACTIVE_LIMIT: u64 = 512 << 20;
const FULL_BYTES: u64 = 26 << 20;
const LEAN_BYTES: u64 = 9 << 20;

pub(super) struct DefaultPool {
    raw: ID3D12Resource,
    space: Space,
    copied: bool,
    placements: u64,
}

impl DefaultPool {
    pub(super) fn open(
        device: &ID3D12Device,
        lean: bool,
        available: Option<u64>,
    ) -> Result<Option<Self>> {
        match reserve_bytes(lean, available) {
            Some(size) => Self::allocate(device, size),
            None => Ok(None),
        }
    }

    pub(super) fn allocate(device: &ID3D12Device, capacity: u64) -> Result<Option<Self>> {
        let Some(raw) = optional_reserve(buffer(
            device,
            capacity,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_FLAG_NONE,
        ))?
        else {
            return Ok(None);
        };
        Ok(Some(Self {
            raw,
            space: Space::new(capacity),
            copied: false,
            placements: 0,
        }))
    }

    pub(super) fn offset(&self, bytes: u64) -> Option<u64> {
        self.space.offset(bytes)
    }

    pub(super) fn destination(&self, offset: u64) -> MeshDestination<'_> {
        MeshDestination {
            resource: &self.raw,
            offset,
        }
    }

    pub(super) fn commit(&mut self, offset: u64, bytes: u64) {
        self.space.commit(offset, bytes);
        self.copied = true;
        self.placements += 1;
    }

    pub(super) fn start(&mut self, slot: usize) {
        self.space.start(slot);
    }

    pub(super) fn retire(&mut self, offset: u64, bytes: u64) {
        self.space.retire(offset, bytes);
    }

    pub(super) fn capacity(&self) -> u64 {
        self.space.capacity
    }
    pub(super) fn needs_transition(&self) -> bool {
        self.copied
    }

    pub(super) fn finish(&mut self, list: &ID3D12GraphicsCommandList) {
        if std::mem::take(&mut self.copied) {
            // The direct queue submits one list per ExecuteCommandLists. The
            // buffer decays to COMMON between submissions and the first copy
            // promotes it to COPY_DEST. All mesh copies precede this barrier.
            transition(
                list,
                &self.raw,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER | D3D12_RESOURCE_STATE_INDEX_BUFFER,
            );
        }
    }

    pub(super) fn stats(&self) -> Value {
        let free = self.space.free.iter().map(|r| r.end - r.start).sum::<u64>();
        json!({
            "capacity_bytes": self.space.capacity,
            "live_bytes": self.space.live,
            "retiring_bytes": self.space.capacity - free - self.space.live,
            "free_bytes": free,
            "largest_free_bytes": self.space.free.iter().map(|r|r.end-r.start).max().unwrap_or(0),
            "placements": self.placements,
            "total_placed_bytes":self.space.placed,
        })
    }
}

pub(super) fn optional_reserve<T>(allocation: Result<T>) -> Result<Option<T>> {
    match allocation {
        Err(e)
            if e.downcast_ref::<windows::core::Error>()
                .is_some_and(|cause| cause.code() == E_OUTOFMEMORY) =>
        {
            Ok(None)
        }
        result => result.map(Some),
    }
}

fn reserve_bytes(lean: bool, available: Option<u64>) -> Option<u64> {
    let bytes = if lean { LEAN_BYTES } else { FULL_BYTES };
    // Leave room for a complete active set even if no page fits the reserve.
    (available? >= ACTIVE_LIMIT + super::FIRST_POOL as u64 + bytes).then_some(bytes)
}

struct Space {
    capacity: u64,
    live: u64,
    placed: u64,
    free: Vec<Range<u64>>,
    retiring: [Vec<Range<u64>>; IN_FLIGHT],
    current: usize,
}

impl Space {
    fn new(capacity: u64) -> Self {
        Self {
            capacity,
            live: 0,
            placed: 0,
            free: std::iter::once(0..capacity).collect(),
            retiring: std::array::from_fn(|_| Vec::new()),
            current: 0,
        }
    }

    fn start(&mut self, slot: usize) {
        self.current = slot;
        let retired = &mut self.retiring[slot];
        if retired.is_empty() {
            return;
        }
        // This slot's completed fence covers both the eviction and any
        // earlier direct-queue submission that used the old page view.
        self.free.append(retired);
        self.free.sort_unstable_by_key(|r| r.start);
        self.free.dedup_by(|next, prev| {
            debug_assert!(prev.end <= next.start);
            if prev.end == next.start {
                prev.end = next.end;
                true
            } else {
                false
            }
        });
    }

    fn offset(&self, bytes: u64) -> Option<u64> {
        if bytes == 0 || !bytes.is_multiple_of(4) {
            return None;
        }
        self.free
            .iter()
            .find(|r| r.end - r.start >= bytes)
            .map(|r| r.start)
    }

    fn commit(&mut self, offset: u64, bytes: u64) {
        debug_assert_eq!(self.offset(bytes), Some(offset));
        let i = self
            .free
            .binary_search_by_key(&offset, |r| r.start)
            .expect("Reserved mesh range");
        self.free[i].start += bytes;
        if self.free[i].is_empty() {
            self.free.remove(i);
        }
        self.live += bytes;
        self.placed += bytes;
    }

    fn retire(&mut self, offset: u64, bytes: u64) {
        self.retiring[self.current].push(offset..offset + bytes);
        self.live -= bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_out_of_memory_skips_an_attempted_reserve() -> Result<()> {
        use anyhow::Context;
        use windows::{Win32::Foundation::E_INVALIDARG, core::Error};
        let failed = |code| -> Result<()> {
            Err(Error::from_hresult(code)).context("Allocating a committed resource")
        };
        assert_eq!(optional_reserve(Ok(7))?, Some(7));
        assert_eq!(optional_reserve(failed(E_OUTOFMEMORY))?, None);
        let error = optional_reserve(failed(E_INVALIDARG)).unwrap_err();
        assert_eq!(error.downcast_ref::<Error>().unwrap().code(), E_INVALIDARG);
        assert!(optional_reserve::<()>(Err(anyhow::anyhow!("out of memory"))).is_err());
        Ok(())
    }

    #[test]
    fn decline_reservation_without_a_known_local_margin() {
        for (lean, bytes) in [(false, FULL_BYTES), (true, LEAN_BYTES)] {
            let limit = ACTIVE_LIMIT + super::super::FIRST_POOL as u64 + bytes;
            assert_eq!(reserve_bytes(lean, None), None);
            assert_eq!(reserve_bytes(lean, Some(0)), None);
            assert_eq!(reserve_bytes(lean, Some(limit - 1)), None);
            assert_eq!(reserve_bytes(lean, Some(limit)), Some(bytes));
        }
    }

    #[test]
    fn reuse_waits_for_the_evicting_slot_and_coalesces_out_of_order() {
        let mut s = Space::new(28);
        s.start(0);
        assert_eq!(s.offset(0), None);
        assert_eq!(s.offset(3), None);
        assert_eq!(s.offset(u64::MAX - 3), None);
        assert_eq!(s.offset(16), Some(0));
        assert_eq!(s.offset(8), Some(0));
        s.commit(0, 8);
        s.commit(8, 4);
        s.commit(12, 12);
        s.retire(12, 12);
        s.retire(0, 8);
        assert_eq!(s.offset(8), None);
        s.start(1);
        assert_eq!(s.offset(4), Some(24));
        s.retire(8, 4);
        s.start(0);
        assert_eq!(s.offset(20), None);
        assert_eq!(s.offset(8), Some(0));
        assert_eq!(s.offset(16), Some(12));
        s.start(1);
        assert_eq!(s.offset(28), Some(0));
        s.commit(0, 28);
        assert_eq!(s.offset(4), None);
        assert_eq!(s.placed, 52);
        assert_eq!(s.live, 28);
    }

    #[test]
    fn wrapped_allocations_keep_each_live_or_retiring_view_disjoint() {
        let mut s = Space::new(1024);
        let mut live: Vec<(u64, u64)> = Vec::new();
        for i in 0..500usize {
            s.start(i % IN_FLIGHT);
            if i % 3 != 0 && !live.is_empty() {
                let (start, bytes) = live.swap_remove(i % live.len());
                s.retire(start, bytes);
            }
            let bytes = 4 * (1 + (i as u64 * 31) % 27);
            if let Some(offset) = s.offset(bytes) {
                s.commit(offset, bytes);
                live.push((offset, bytes));
            }
            let mut all = live
                .iter()
                .map(|&(offset, n)| offset..offset + n)
                .chain(s.free.iter().cloned())
                .chain(s.retiring.iter().flatten().cloned())
                .collect::<Vec<_>>();
            all.sort_unstable_by_key(|r| r.start);
            let mut start = 0;
            for span in all {
                assert!(!span.is_empty());
                assert_eq!(span.start, start);
                start = span.end;
            }
            assert_eq!(start, s.capacity);
            assert_eq!(s.live, live.iter().map(|x| x.1).sum::<u64>());
        }
        assert!(s.placed > s.capacity * 6);
    }

    #[test]
    fn captured_walk_capacity_handles_the_two_final_stone_pages_separately() {
        let full = [
            505_944, 198_468, 3_114_972, 224_268, 1_301_544, 8_275_392, 8_631_840, 2_559_792,
            188_796, 245_544, 245_832,
        ];
        let lean = [
            505_944, 198_468, 350_808, 224_268, 3_114_972, 1_301_544, 2_559_792, 278_856,
        ];
        for (requests, capacity) in [(full.as_slice(), FULL_BYTES), (lean.as_slice(), LEAN_BYTES)] {
            let mut space = Space::new(capacity);
            for &n in requests {
                let offset = space
                    .offset(n)
                    .expect("Walk demand exceeds the configured pool");
                space.commit(offset, n);
            }
            assert_eq!(space.live, requests.iter().sum::<u64>());
            assert_eq!(space.offset(capacity), None);
        }
    }
}
