//! Scene-owned staging for mesh pages arriving after the first frame.
use super::MeshStaging;
use crate::{IN_FLIGHT, resource::buffer};
use anyhow::Result;
use windows::Win32::{Foundation::E_OUTOFMEMORY, Graphics::Direct3D12::*};

const ALIGNMENT: usize = 256;
const FULL_BYTES: usize = 10 << 20;
const LEAN_BYTES: usize = 4 << 20;

pub(crate) struct PageStage {
    resource: ID3D12Resource,
    ring: Ring,
}

impl PageStage {
    pub(crate) fn open(device: &ID3D12Device, lean: bool) -> Result<Option<Self>> {
        let capacity = if lean { LEAN_BYTES } else { FULL_BYTES };
        let resource = match buffer(
            device,
            capacity as u64,
            D3D12_HEAP_TYPE_UPLOAD,
            D3D12_RESOURCE_STATE_GENERIC_READ,
            D3D12_RESOURCE_FLAG_NONE,
        ) {
            Ok(resource) => resource,
            Err(e)
                if e.downcast_ref::<windows::core::Error>()
                    .is_some_and(|cause| cause.code() == E_OUTOFMEMORY) =>
            {
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        Ok(Some(Self {
            resource,
            ring: Ring::new(capacity),
        }))
    }

    pub(crate) fn capacity(&self) -> usize {
        self.ring.capacity
    }

    /// Queue::start has acquired the retired slot on the direct queue.
    pub(crate) fn start(&mut self, slot: usize) {
        self.ring.start(slot);
    }

    pub(crate) fn reserve(&mut self, len: usize) -> Option<MeshStaging<'_>> {
        let offset = self.ring.reserve(len)?;
        Some(MeshStaging {
            resource: &self.resource,
            offset,
            len,
        })
    }
}

#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}

struct Ring {
    capacity: usize,
    head: usize,
    slot: Option<usize>,
    live: [[Option<Span>; 2]; IN_FLIGHT],
}

impl Ring {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            head: 0,
            slot: None,
            live: [[None; 2]; IN_FLIGHT],
        }
    }

    fn start(&mut self, slot: usize) {
        self.live[slot] = [None; 2];
        if self.live.iter().flatten().all(Option::is_none) {
            self.head = 0;
        }
        self.slot = Some(slot);
    }

    fn reserve(&mut self, len: usize) -> Option<usize> {
        let slot = self.slot?;
        if len == 0 {
            return None;
        }
        let padded = len.checked_next_multiple_of(ALIGNMENT)?;
        let span = self
            .fit(self.head, padded)
            .or_else(|| self.fit(0, padded))?;
        // A slot can append contiguous bytes, wrap once, and append again.
        // The second span begins at zero so a second wrap would overlap it.
        let ranges = &mut self.live[slot];
        if let Some(previous) = ranges.iter_mut().flatten().next_back()
            && previous.end == span.start
        {
            previous.end = span.end;
        } else {
            *ranges.iter_mut().find(|entry| entry.is_none())? = Some(span);
        }
        self.head = span.end;
        Some(span.start)
    }

    fn fit(&self, start: usize, len: usize) -> Option<Span> {
        let end = start.checked_add(len)?;
        let overlaps_live = self
            .live
            .iter()
            .flatten()
            .flatten()
            .any(|span| start < span.end && span.start < end);
        (end <= self.capacity && !overlaps_live).then_some(Span { start, end })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_budgets_cover_individual_route_pages_and_fall_back_under_pressure() {
        for (capacity, large) in [(FULL_BYTES, 8_631_840), (LEAN_BYTES, 3_114_972)] {
            let mut ring = Ring::new(capacity);
            assert_eq!(ring.reserve(224_268), None);
            ring.start(0);
            assert_eq!(ring.reserve(large), Some(0));
            ring.start(1);
            assert_eq!(ring.reserve(large), None);
            assert_eq!(
                ring.reserve(224_268),
                Some(large.next_multiple_of(ALIGNMENT))
            );
            ring.start(0);
            assert_eq!(ring.reserve(large), Some(0));
        }
    }

    #[test]
    fn consecutive_walk_uploads_fit_after_a_gap() {
        let mut ring = Ring::new(FULL_BYTES);
        ring.start(0);
        assert_eq!(ring.reserve(3_114_972), Some(0));
        ring.start(1);
        ring.start(2);
        ring.start(0);
        // Two consecutive frames at ticks 156 and 166 on a 96-frame walk.
        assert_eq!(ring.reserve(1_301_544), Some(0));
        ring.start(1);
        assert_eq!(
            ring.reserve(8_275_392),
            Some(1_301_544usize.next_multiple_of(ALIGNMENT))
        );
        ring.start(2);
        assert_eq!(ring.reserve(8_631_840), None);
    }

    #[test]
    fn ring_checks_bounds_and_pads_continuous_requests() {
        let mut ring = Ring::new(FULL_BYTES);
        assert_eq!(ring.reserve(1), None);
        ring.start(0);
        assert_eq!(ring.reserve(0), None);
        assert_eq!(ring.reserve(usize::MAX), None);
        assert_eq!(ring.reserve(FULL_BYTES + 1), None);
        for offset in (0..FULL_BYTES).step_by(ALIGNMENT) {
            assert_eq!(ring.reserve(1), Some(offset));
        }
        assert_eq!(ring.reserve(1), None);
        ring.start(1);
        assert_eq!(ring.reserve(1), None);
        ring.start(0);
        assert_eq!(ring.reserve(FULL_BYTES), Some(0));
    }

    #[test]
    fn ring_wraps_and_reuses_only_the_retired_slot() {
        let block = ALIGNMENT;
        let mut ring = Ring::new(8 * block);
        ring.start(0);
        assert_eq!(ring.reserve(3 * block), Some(0));
        ring.start(1);
        assert_eq!(ring.reserve(2 * block), Some(3 * block));
        ring.start(2);
        assert_eq!(ring.reserve(2 * block), Some(5 * block));
        ring.start(0);
        // Four blocks are free, but separated by both in-flight slots.
        assert_eq!(ring.reserve(4 * block), None);
        assert_eq!(ring.reserve(block), Some(7 * block));
        assert_eq!(ring.reserve(2 * block), Some(0));
        assert_eq!(ring.reserve(2 * block), None);
        assert_eq!(ring.reserve(block), Some(2 * block));
        ring.start(1);
        assert_eq!(ring.reserve(3 * block), None);
        assert_eq!(ring.reserve(2 * block), Some(3 * block));
        assert_eq!(ring.reserve(block), None);
    }

    #[test]
    fn randomized_restarts_and_requests_match_a_block_ownership_model() {
        const BLOCKS: usize = 19;
        let mut ring = Ring::new(BLOCKS * ALIGNMENT);
        let mut owners = [None; BLOCKS];
        let mut head = 0;
        let mut state = 0x13ce_58f3_8bc2_af91u64;
        let mut random = |limit: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 32) as usize % limit
        };
        let mut wraps = 0;
        let mut fallbacks = 0;
        for _ in 0..2_000 {
            let slot = random(IN_FLIGHT);
            ring.start(slot);
            for owner in &mut owners {
                if *owner == Some(slot) {
                    *owner = None;
                }
            }
            if owners.iter().all(Option::is_none) {
                head = 0;
            }
            for _ in 0..random(8) {
                let len = 1 + random(7 * ALIGNMENT);
                let blocks = len.div_ceil(ALIGNMENT);
                let expected = [head, 0].into_iter().find(|start| {
                    owners
                        .get(*start..start + blocks)
                        .is_some_and(|span| span.iter().all(Option::is_none))
                });
                assert_eq!(ring.reserve(len), expected.map(|start| start * ALIGNMENT));
                if let Some(start) = expected {
                    wraps += usize::from(start < head);
                    head = start + blocks;
                    owners[start..head].fill(Some(slot));
                } else {
                    fallbacks += 1;
                }
            }
        }
        assert!(wraps > 0);
        assert!(fallbacks > 0);
    }
}
