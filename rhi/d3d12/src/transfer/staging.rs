//! Texture uploads owned by one forest startup queue, through its last fence.
use super::*;
use crate::queue::Slot;

const BUFFER_LIMIT: u64 = 8 << 20;
const RETAIN_LIMIT: u64 = 32 << 20;

#[derive(Default)]
pub(crate) struct StagingStats {
    pub copies: u32,
    pub reused: u32,
    pub peak_retained_bytes: u64,
}

#[derive(Default)]
pub(crate) struct MaterialStaging {
    ready: Vec<(u64, ID3D12Resource)>,
    pending: Vec<(u64, ID3D12Resource)>,
    retained: u64,
    pub stats: StagingStats,
}

impl MaterialStaging {
    pub fn upload(
        &mut self,
        device: &ID3D12Device,
        slot: &mut Slot,
        dest: &ID3D12Resource,
        count: u32,
        packed: &[u8],
    ) -> Result<()> {
        let copy = TextureUpload::with_buffer(device, dest, 0, count, packed.len(), |size| {
            let index = self.ready.iter().position(|&(bytes, _)| bytes == size)?;
            self.retained -= charge(size);
            self.stats.reused += 1;
            Some(self.ready.swap_remove(index).1)
        })?;
        let size = copy.layout.staging_bytes();
        let buffer = copy.record_once(&slot.list, packed)?;
        self.pending.push((size, buffer));
        self.stats.copies += 1;
        Ok(())
    }

    // Only the owner calls this, after a successful fence wait. On a failed
    // signal or wait the entire batch stays in the queue's Lifetime.
    pub fn retire(&mut self) {
        for (size, buffer) in self.pending.drain(..) {
            if retain(self.retained, size) {
                self.retained += charge(size);
                self.ready.push((size, buffer));
            }
        }
        self.stats.peak_retained_bytes = self.stats.peak_retained_bytes.max(self.retained);
    }
}

fn charge(size: u64) -> u64 {
    size.next_multiple_of(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT as u64)
}

fn retain(retained: u64, size: u64) -> bool {
    size <= BUFFER_LIMIT && charge(size) <= RETAIN_LIMIT.saturating_sub(retained)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_by_resource_alignment_and_individual_size() {
        assert_eq!(charge(16), 64 << 10);
        assert!(retain(24 << 20, BUFFER_LIMIT));
        assert!(!retain(0, BUFFER_LIMIT + 1));
        assert!(!retain(RETAIN_LIMIT - 16, 16));
        assert!(!retain(RETAIN_LIMIT, 16));
    }
}
