use super::{Shared, memory::lock, support::ask};
use crate::platform::IN_FLIGHT;
use std::{
    collections::VecDeque,
    ffi::{CString, c_void},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
};
use windows::{
    Win32::{
        Graphics::{Direct3D12::*, Dxgi::Common::*},
        System::Memory::*,
    },
    core::Interface,
};

const PLACES: u32 = 8192;
const BYTES: usize = PLACES as usize * size_of::<[u32; 2]>();

pub type Passes = Vec<(u32, CString)>;

struct Room(Shared<*mut c_void>);
impl Room {
    fn new() -> Option<Self> {
        // SAFETY: Takes fresh memory of this size.
        let at = unsafe { VirtualAlloc(None, BYTES, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        (!at.is_null()).then(|| Self(Shared(at)))
    }
    fn read(&self) -> Vec<[u32; 2]> {
        let at = self.0.0.cast::<[u32; 2]>();
        let pair = |i: usize| {
            // SAFETY: The memory holds `PLACES` pairs, zero at first. The GPU may
            // write them meanwhile, so the read is volatile.
            unsafe { at.add(i).read_volatile() }
        };
        (0..PLACES as usize).map(pair).collect()
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        // SAFETY: `Marks` drops the heap over this memory first, and the device
        // drops `Marks` when its queues are idle.
        let _ = unsafe { VirtualFree(self.0.0, 0, MEM_RELEASE) };
    }
}

pub struct Marks {
    _keep: (Shared<ID3D12Resource>, Shared<ID3D12Heap>),
    room: Room,
    address: u64,
    next: AtomicU32,
    sent: Mutex<VecDeque<Passes>>,
}

impl Marks {
    pub fn open(device: &ID3D12Device) -> Option<Self> {
        let heaps = D3D12_FEATURE_DATA_EXISTING_HEAPS::default();
        let heaps = ask(device, D3D12_FEATURE_EXISTING_HEAPS, heaps).ok()?;
        let writes = D3D12_FEATURE_DATA_D3D12_OPTIONS3::default();
        let writes = ask(device, D3D12_FEATURE_D3D12_OPTIONS3, writes).ok()?;
        let writes = writes.WriteBufferImmediateSupportFlags;
        if !heaps.Supported.as_bool() || !writes.contains(D3D12_COMMAND_LIST_SUPPORT_FLAG_DIRECT) {
            return None;
        }
        let room = Room::new()?;
        let mut buffer = None::<ID3D12Resource>;
        // SAFETY: The heap covers one whole region of VirtualAlloc, which is as
        // large as the buffer and outlives both. The call writes `buffer`.
        let heap = unsafe {
            let newer = device.cast::<ID3D12Device3>().ok()?;
            let heap: ID3D12Heap = newer.OpenExistingHeapFromAddress(room.0.0).ok()?;
            let shared = D3D12_HEAP_FLAG_SHARED_CROSS_ADAPTER;
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: BYTES as u64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: if heap.GetDesc().Flags.contains(shared) {
                    D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER
                } else {
                    D3D12_RESOURCE_FLAG_NONE
                },
                ..Default::default()
            };
            let state = D3D12_RESOURCE_STATE_COMMON;
            device
                .CreatePlacedResource(&heap, 0, &desc, state, None, &mut buffer)
                .ok()?;
            heap
        };
        let buffer = buffer?;
        Some(Self {
            // SAFETY: Returns the address of a buffer.
            address: unsafe { buffer.GetGPUVirtualAddress() },
            _keep: (Shared(buffer), Shared(heap)),
            room,
            next: 1.into(),
            sent: Mutex::default(),
        })
    }

    pub fn begin(&self, list: &ID3D12GraphicsCommandList4) -> u32 {
        let pass = self.next.fetch_add(1, Ordering::Relaxed);
        self.write(list, pass, 0, D3D12_WRITEBUFFERIMMEDIATE_MODE_MARKER_IN);
        pass
    }
    pub fn end(&self, list: &ID3D12GraphicsCommandList4, pass: u32) {
        self.write(list, pass, 4, D3D12_WRITEBUFFERIMMEDIATE_MODE_MARKER_OUT)
    }
    fn write(
        &self,
        list: &ID3D12GraphicsCommandList4,
        pass: u32,
        offset: u64,
        mode: D3D12_WRITEBUFFERIMMEDIATE_MODE,
    ) {
        let word = D3D12_WRITEBUFFERIMMEDIATE_PARAMETER {
            Dest: self.address + (pass % PLACES) as u64 * 8 + offset,
            Value: pass,
        };
        // SAFETY: The list copies both structures. The word is inside of the
        // buffer, which lives until the queues are idle.
        unsafe { list.WriteBufferImmediate(1, &word, Some(&mode)) }
    }

    pub fn sent(&self, passes: Passes) {
        let mut sent = lock(&self.sent);
        sent.push_back(passes);
        if sent.len() > IN_FLIGHT + 1 {
            sent.pop_front();
        }
    }
    pub fn report(&self) -> Option<String> {
        around(lock(&self.sent).iter().flatten(), &self.room.read())
    }
}

fn around<'a>(
    passes: impl Iterator<Item = &'a (u32, CString)>,
    words: &[[u32; 2]],
) -> Option<String> {
    let mut last: Option<&CString> = None;
    for (pass, name) in passes {
        let place = words[(pass % PLACES) as usize];
        let [begun, done] = place.map(|w| w == *pass);
        let reused = place.iter().any(|w| w.wrapping_sub(*pass) as i32 > 0);
        if !done && reused {
            continue;
        }
        if !done {
            let last = last.map_or("no pass finished".into(), |l| {
                format!("last finished pass {l:?}")
            });
            let state = if begun { "" } else { ", not begun" };
            return Some(format!("{last}, first unfinished {name:?}{state}"));
        }
        last = Some(name)
    }
    last.map(|l| format!("every pass finished, last {l:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Adapter, Config, Direct3d12, Options};
    use taktvale_gpu::{
        Commands as _, Copies as _, Device as _, Error, Recording as _, Submission,
    };
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED;

    #[test]
    fn a_report_names_the_passes_on_both_sides_of_the_stop() {
        let passes = [(PLACES + 1, c"sky"), (7, c"light"), (3, c"text")];
        let passes = passes.map(|(pass, name)| (pass, name.to_owned()));
        for (begun, done, said) in [
            (
                0,
                0,
                r#"no pass finished, first unfinished "sky", not begun"#,
            ),
            (1, 0, r#"no pass finished, first unfinished "sky""#),
            (
                1,
                1,
                r#"last finished pass "sky", first unfinished "light", not begun"#,
            ),
            (
                3,
                2,
                r#"last finished pass "light", first unfinished "text""#,
            ),
            (3, 3, r#"every pass finished, last "text""#),
        ] {
            let mut words = vec![[1; 2]; PLACES as usize];
            for (i, (pass, _)) in passes.iter().enumerate() {
                let word = &mut words[(pass % PLACES) as usize];
                if i < begun {
                    word[0] = *pass
                }
                if i < done {
                    word[1] = *pass
                }
            }
            assert_eq!(around(passes.iter(), &words).unwrap(), said)
        }
        assert_eq!(around([].iter(), &[]), None)
    }

    #[test]
    fn a_pass_whose_place_a_later_one_took_is_not_the_one_that_stopped() {
        let passes = [(1, c"sky"), (PLACES + 1, c"light")];
        let passes = passes.map(|(pass, name)| (pass, name.to_owned()));
        for (done, said) in [
            (1, r#"last finished pass "sky", first unfinished "light""#),
            (PLACES + 1, r#"every pass finished, last "light""#),
        ] {
            let words = [[0; 2], [PLACES + 1, done]];
            assert_eq!(around(passes.iter(), &words).unwrap(), said)
        }
    }

    #[test]
    fn a_lost_device_says_why_and_which_pass_it_did_not_reach() {
        let options = Options {
            adapter: Adapter::Warp,
            ..Default::default()
        };
        let mut d = Direct3d12::open(Config {
            options,
            ..Default::default()
        })
        .unwrap();
        let submit = |d: &mut Direct3d12, recorded: [&str; 2]| -> Submission {
            let r = d.record().unwrap();
            let [b, a] = recorded.map(|name| {
                let pass = r.commands().unwrap().copies(name, None);
                pass.end().finish()
            });
            r.submit([a, b]).unwrap()
        };
        let first = submit(&mut d, ["second", "first"]);
        d.wait(first).unwrap();
        // SAFETY: Every interface is alive during its calls.
        let fence = unsafe {
            let fence: ID3D12Fence = d.device().CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            d.queue().Wait(&fence, 1).unwrap();
            fence
        };
        submit(&mut d, ["fourth", "third"]);
        if let Some(marks) = &d.core.marks {
            let passes = r#"last finished pass "second", first unfinished "third", not begun"#;
            assert_eq!(marks.report().unwrap(), passes)
        }
        // SAFETY: As above.
        unsafe { d.device().cast::<ID3D12Device5>().unwrap().RemoveDevice() }
        let present = d.core.fault("present", DXGI_ERROR_DEVICE_REMOVED.into());
        let messages = d.messages().unwrap_err();
        let record = d.record().map(|_| ()).unwrap_err();
        for lost in [present, messages, record] {
            let Error::Lost(text) = &lost else {
                panic!("{lost}")
            };
            let why = text.split_once("D3D12 device removed").unwrap().1;
            assert!(why.contains("(0x887A") && !why.contains("DRED"), "{text}");
            assert_eq!(why.contains(", last"), d.core.marks.is_some(), "{text}")
        }
        drop(fence)
    }
}
