use crate::{IN_FLIGHT, platform::Platform, timestamps::Stamps};
use anyhow::{Context, Result, bail, ensure};
use std::{
    mem::ManuallyDrop,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Graphics::Direct3D12::*,
        System::Threading::{CreateEventW, WaitForSingleObject},
    },
    core::Interface,
};

const DIRECT: D3D12_COMMAND_LIST_TYPE = D3D12_COMMAND_LIST_TYPE_DIRECT;

struct Event(HANDLE);
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: We own the event and are not waiting on it.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(crate) struct Slot {
    allocator: ID3D12CommandAllocator,
    pub list: ID3D12GraphicsCommandList,
    pub stamps: Stamps,
    pub uploads: Vec<ID3D12Resource>,
    fence: u64,
}

impl Slot {
    fn new(device: &ID3D12Device) -> Result<Self> {
        // SAFETY: The device owns this matching direct allocator and list.
        // Close the initially open list before its first reset.
        unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, DIRECT, &allocator, None)?;
            list.Close()?;
            Ok(Self {
                allocator,
                list,
                stamps: Stamps::new(device)?,
                uploads: Vec::new(),
                fence: 0,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(
    not(feature = "forest"),
    expect(dead_code, reason = "Only forest traces read slot retirement timings")
)]
pub struct RetireCpu {
    pub fence_wait_ns: u64,
    pub timestamps_ns: u64,
    pub release_ns: u64,
    pub released_refs: usize,
}

pub(crate) struct Queue {
    pub raw: ID3D12CommandQueue,
    pub frequency: u64,
    event: Event,
    fence: ID3D12Fence,
    slots: Vec<Slot>,
    submitted: u64,
    // A failed Signal can leave a list in flight without a fence value.
    untracked: bool,
    recording: bool,
}

impl Queue {
    pub fn new(device: &ID3D12Device) -> Result<Self> {
        Self::attach(device, Self::create_direct(device)?)
    }

    pub(crate) fn create_direct(device: &ID3D12Device) -> Result<ID3D12CommandQueue> {
        // SAFETY: The direct queue descriptor remains valid for the call.
        Ok(unsafe {
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: DIRECT,
                ..Default::default()
            })?
        })
    }

    pub(crate) fn attach(device: &ID3D12Device, raw: ID3D12CommandQueue) -> Result<Self> {
        // SAFETY: The device owns this queue. All outputs are live through each
        // call. The fence and auto-reset event are private to this owner.
        unsafe {
            let frequency = raw.GetTimestampFrequency()?;
            ensure!(frequency > 0, "Invalid D3D12 timestamp frequency");
            Ok(Self {
                frequency,
                raw,
                event: Event(CreateEventW(None, false, false, None)?),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                slots: (0..IN_FLIGHT)
                    .map(|_| Slot::new(device))
                    .collect::<Result<_>>()?,
                submitted: 0,
                untracked: false,
                recording: false,
            })
        }
    }
    pub fn index(&self) -> usize {
        (self.submitted % IN_FLIGHT as u64) as usize
    }
    pub fn completed(&self, platform: &Platform) -> Result<u64> {
        // SAFETY: The fence remains owned by the queue.
        let value = unsafe { self.fence.GetCompletedValue() };
        if value == u64::MAX {
            platform.healthy()?;
            bail!("D3D12 fence reported device loss");
        }
        Ok(value)
    }
    fn wait(&self, platform: &Platform, value: u64) -> Result<()> {
        if self.completed(platform)? >= value {
            return Ok(());
        }
        let start = Instant::now();
        // SAFETY: Both handles are retained until the fence completes or this
        // queue is quarantined. Always re-read the value after a wake.
        unsafe {
            self.fence.SetEventOnCompletion(value, self.event.0)?;
            loop {
                match WaitForSingleObject(self.event.0, 250) {
                    WAIT_OBJECT_0 | WAIT_TIMEOUT => {}
                    WAIT_FAILED => return Err(windows::core::Error::from_win32().into()),
                    code => bail!("Unexpected D3D12 fence wait status {code:?}"),
                }
                if self.completed(platform)? >= value {
                    return Ok(());
                }
                ensure!(
                    start.elapsed() < Duration::from_secs(30),
                    "D3D12 fence {value} timed out"
                );
            }
        }
    }
    pub fn idle(&mut self, platform: &Platform) -> Result<()> {
        if self.untracked {
            self.signal()?;
        }
        self.wait(platform, self.submitted)
    }

    pub fn retire(&mut self, platform: &Platform, index: usize) -> Result<Option<(u64, Vec<u64>)>> {
        self.retire_with_cpu(platform, index, None)
    }

    pub fn retire_with_cpu(
        &mut self,
        platform: &Platform,
        index: usize,
        cpu: Option<&mut RetireCpu>,
    ) -> Result<Option<(u64, Vec<u64>)>> {
        let value = self.slots[index].fence;
        if value == 0 {
            return Ok(None);
        }
        let start = cpu.as_ref().map(|_| Instant::now());
        self.wait(platform, value)?;
        let waited = start.map(|_| Instant::now());
        let slot = &mut self.slots[index];
        // SAFETY: The fence was signalled after the slot's timestamp resolve.
        let times = unsafe { slot.stamps.read(self.frequency)? };
        let read = start.map(|_| Instant::now());
        let released_refs = slot.uploads.len();
        slot.uploads.clear();
        if let (Some(cpu), Some(start), Some(waited), Some(read)) = (cpu, start, waited, read) {
            let release_ns = read.elapsed().as_nanos() as u64;
            *cpu = RetireCpu {
                fence_wait_ns: waited.duration_since(start).as_nanos() as u64,
                timestamps_ns: read.duration_since(waited).as_nanos() as u64,
                release_ns,
                released_refs,
            };
        }
        slot.fence = 0;
        Ok(Some((value, times)))
    }
    #[cfg(feature = "forest")]
    pub fn active(&mut self) -> Result<&mut Slot> {
        ensure!(self.recording, "No open D3D12 frame");
        let index = self.index();
        Ok(&mut self.slots[index])
    }

    pub fn start(&mut self) -> Result<&mut Slot> {
        ensure!(
            !self.untracked && !self.recording,
            "D3D12 recording aborted"
        );
        ensure!(
            self.submitted < u64::MAX - 1,
            "Direct queue fence exhausted"
        );
        let index = self.index();
        let slot = &mut self.slots[index];
        ensure!(slot.fence == 0, "Retire the frame slot before reuse");
        // SAFETY: The initial list is closed. Subsequent resets require retirement
        // of both the list and the corresponding allocator by the same queue.
        unsafe {
            slot.allocator.Reset()?;
            slot.list.Reset(&slot.allocator, None)?;
        }
        self.recording = true;
        Ok(slot)
    }
    fn signal(&mut self) -> Result<()> {
        let value = self.submitted + 1;
        // SAFETY: We own both interfaces. Only this queue signals this fence.
        unsafe {
            self.raw
                .Signal(&self.fence, value)
                .context("Signalling the direct queue")?;
        }
        let index = self.index();
        self.slots[index].fence = value;
        self.untracked = false;
        self.submitted = value;
        Ok(())
    }
    pub fn submit(&mut self) -> Result<u64> {
        self.execute(|| Ok(()))?;
        Ok(self.submitted)
    }

    pub fn execute<T>(&mut self, after: impl FnOnce() -> Result<T>) -> Result<T> {
        ensure!(self.recording, "No open D3D12 frame");
        let slot = &self.slots[self.index()];
        slot.stamps.resolve(&slot.list);
        // SAFETY: This direct list is closed just once. The allocator, staging
        // resources and resident scene live through retirement or device loss.
        unsafe {
            slot.list.Close()?;
            let list = slot.list.cast::<ID3D12CommandList>()?;
            self.recording = false;
            self.untracked = true;
            self.raw.ExecuteCommandLists(&[Some(list)]);
        }
        let status = after();
        self.signal()?;
        status
    }
}

/// D3D12 command lists do not retain the resources they use. On an
/// unrecoverable fence error with a live device, keep the entire submission
/// alive until process exit instead of risking an in-flight release.
pub(crate) struct Lifetime<T> {
    pub platform: Platform,
    pub queue: ManuallyDrop<Queue>,
    pub resources: ManuallyDrop<T>,
}

#[cfg(feature = "forest")]
impl<T: Default> Lifetime<T> {
    /// Keep the direct queue after upload. Give the renderer a new fence
    /// and allocator ring so its first frame always starts in slot zero.
    pub fn into_render_queue(mut self) -> Result<(Queue, T)> {
        let queue = &self.queue;
        ensure!(
            !queue.recording && !queue.untracked && queue.slots.iter().all(|slot| slot.fence == 0),
            "Retire all D3D12 upload slots before handing off the queue"
        );
        let render = Queue::attach(&self.platform.device, queue.raw.clone())?;
        Ok((render, std::mem::take(&mut *self.resources)))
    }
}

impl<T> Drop for Lifetime<T> {
    fn drop(&mut self) {
        if let Err(e) = self.queue.idle(&self.platform)
            && self.platform.healthy().is_ok()
        {
            eprintln!("Preserving in-flight D3D12 resources after failed shutdown: {e:#}");
            return;
        }
        // SAFETY: All work is complete or the device is removed. These two
        // fields are only taken here, exactly once.
        unsafe {
            ManuallyDrop::drop(&mut self.resources);
            ManuallyDrop::drop(&mut self.queue);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Adapter, Options, Validation};
    use windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_FLAG3_SOFTWARE;

    #[test]
    #[ignore = "run alone on the Windows software adapter"]
    fn removed_software_device_never_retires_a_slot() -> Result<()> {
        let platform = Platform::open(Options {
            adapter: Adapter::Warp,
            validation: Validation::Debug,
        })?;
        let queue = Queue::new(&platform.device)?;
        assert_eq!(queue.completed(&platform)?, 0);
        // SAFETY: Only the dedicated test process's WARP device is removed.
        // There is no submitted work and no hardware adapter in this test.
        unsafe {
            ensure!(
                platform
                    .adapter
                    .GetDesc3()?
                    .Flags
                    .contains(DXGI_ADAPTER_FLAG3_SOFTWARE),
                "Expected the software adapter"
            );
            platform.device.cast::<ID3D12Device5>()?.RemoveDevice();
        }
        ensure!(platform.healthy().is_err(), "Expected device removal");
        ensure!(
            queue.completed(&platform).is_err(),
            "Removal counted as completion"
        );
        ensure!(
            queue.wait(&platform, 1).is_err(),
            "Wait accepted a lost device"
        );
        Ok(())
    }
}
