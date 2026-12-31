use super::{Shared, fault, format::formats, loader::Sheet, marks::Marks};
use crate::platform::Platform;
use std::sync::{
    Mutex, MutexGuard, PoisonError,
    atomic::{AtomicU64, Ordering},
};
use taktvale_gpu::{BufferDesc, BufferUse, Error, Result, Shape, Support, TextureDesc, TextureUse};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::{Direct3D12::*, Dxgi::Common::*},
    },
    core::{HSTRING, Interface},
};

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Core {
    pub platform: Shared<Platform>,
    pub device: Shared<ID3D12Device>,
    /// Only with enhanced barriers, which need textures that start in a layout.
    pub modern: Option<Shared<ID3D12Device10>>,
    pub support: Support,
    pub copies: Shared<ID3D12CommandQueue>,
    pub copied: Shared<ID3D12Fence>,
    pub last_copy: Mutex<u64>,
    /// Batches that were dropped before their copies were done.
    pub dropped: Mutex<Vec<(u64, Vec<Shared<ID3D12Resource>>)>>,
    /// What closed loaders leave to the next ones. Their copies may still run.
    pub sheets: Mutex<Vec<Sheet>>,
    pub made: AtomicU64,
    pub marks: Option<Marks>,
}

impl Drop for Core {
    fn drop(&mut self) {
        let last = *lock(&self.last_copy);
        let _ = self.wait_for_copies(last);
    }
}

impl Core {
    pub fn removed(&self) -> Option<String> {
        let why = self.platform.0.healthy().err()?;
        let passes = self.marks.as_ref().and_then(Marks::report);
        Some(match passes {
            Some(passes) => format!("{why:#}, {passes}"),
            None => format!("{why:#}"),
        })
    }
    pub fn fault(&self, place: &str, e: windows::core::Error) -> Error {
        match (fault(place, e), self.removed()) {
            (Error::Lost(text), Some(why)) => Error::Lost(format!("{text}: {why}")),
            (e, _) => e,
        }
    }
    pub fn count(&self) {
        self.made.fetch_add(1, Ordering::Relaxed);
    }
    pub fn signal_copies(&self, list: &ID3D12GraphicsCommandList4) -> Result<u64> {
        let mut last = lock(&self.last_copy);
        // SAFETY: The list is closed and its memory lives until the fence says so.
        unsafe {
            self.copies.0.ExecuteCommandLists(&[list.cast().ok()]);
            *last += 1;
            self.copies.0.Signal(&self.copied.0, *last)
        }
        .map_err(|e| self.fault("copy queue", e))?;
        Ok(*last)
    }
    pub fn trim(&self) {
        let (copied, mut spare) = (self.copies_done(), true);
        lock(&self.sheets).retain(|s| s.value > copied || std::mem::take(&mut spare))
    }
    pub fn wait_for_copies(&self, value: u64) -> windows::core::Result<()> {
        if self.copies_done() >= value {
            return Ok(());
        }
        // SAFETY: Without an event the call returns when the value is reached.
        unsafe { self.copied.0.SetEventOnCompletion(value, HANDLE::default()) }
    }
    pub fn copies_done(&self) -> u64 {
        // SAFETY: Reads one number.
        unsafe { self.copied.0.GetCompletedValue() }
    }

    pub fn buffer(
        &self,
        name: &str,
        size: u64,
        heap: D3D12_HEAP_TYPE,
        flags: D3D12_RESOURCE_FLAGS,
    ) -> Result<ID3D12Resource> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let state = match heap {
            D3D12_HEAP_TYPE_UPLOAD => D3D12_RESOURCE_STATE_GENERIC_READ,
            D3D12_HEAP_TYPE_READBACK => D3D12_RESOURCE_STATE_COPY_DEST,
            _ => D3D12_RESOURCE_STATE_COMMON,
        };
        let heap = D3D12_HEAP_PROPERTIES {
            Type: heap,
            ..Default::default()
        };
        let mut out = None::<ID3D12Resource>;
        self.count();
        // SAFETY: Every structure outlives the call, which writes `out`.
        unsafe {
            let flags = D3D12_HEAP_FLAG_CREATE_NOT_ZEROED;
            self.device
                .0
                .CreateCommittedResource(&heap, flags, &desc, state, None, &mut out)
        }
        .map_err(|e| self.fault(name, e))?;
        self.named(out, name)
    }
    pub fn device_buffer(&self, desc: &BufferDesc) -> Result<ID3D12Resource> {
        let flags = if desc.uses.contains(BufferUse::STORAGE_WRITE) {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        };
        let size = desc.size.next_multiple_of(256);
        self.buffer(desc.name, size, D3D12_HEAP_TYPE_DEFAULT, flags)
    }

    pub fn texture(&self, desc: &TextureDesc, loaded: bool) -> Result<ID3D12Resource> {
        let (old, clear) = (resource_desc(desc)?, clear_value(desc));
        let clear = clear.as_ref().map(|c| c as *const _);
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let flags = D3D12_HEAP_FLAG_CREATE_NOT_ZEROED;
        let mut out = None::<ID3D12Resource>;
        self.count();
        // SAFETY: Every structure outlives the call, which writes `out`.
        unsafe {
            match &self.modern {
                Some(d) => {
                    let layout = if loaded {
                        D3D12_BARRIER_LAYOUT_COMMON
                    } else {
                        D3D12_BARRIER_LAYOUT_UNDEFINED
                    };
                    let none = None::<&ID3D12ProtectedResourceSession>;
                    d.0.CreateCommittedResource3(
                        &heap,
                        flags,
                        &newer(&old),
                        layout,
                        clear,
                        none,
                        None,
                        &mut out,
                    )
                }
                None => {
                    let state = D3D12_RESOURCE_STATE_COMMON;
                    self.device
                        .0
                        .CreateCommittedResource(&heap, flags, &old, state, clear, &mut out)
                }
            }
        }
        .map_err(|e| self.fault(desc.name, e))?;
        self.named(out, desc.name)
    }
    pub fn placed(
        &self,
        desc: &TextureDesc,
        heap: &ID3D12Heap,
        offset: u64,
    ) -> Result<ID3D12Resource> {
        let (old, clear) = (resource_desc(desc)?, clear_value(desc));
        let clear = clear.as_ref().map(|c| c as *const _);
        let mut out = None::<ID3D12Resource>;
        self.count();
        // SAFETY: The heap is larger than the offset plus the size that the
        // device reported for this description.
        unsafe {
            match &self.modern {
                Some(d) => {
                    let layout = D3D12_BARRIER_LAYOUT_UNDEFINED;
                    d.0.CreatePlacedResource2(
                        heap,
                        offset,
                        &newer(&old),
                        layout,
                        clear,
                        None,
                        &mut out,
                    )
                }
                None => {
                    let state = D3D12_RESOURCE_STATE_COMMON;
                    self.device
                        .0
                        .CreatePlacedResource(heap, offset, &old, state, clear, &mut out)
                }
            }
        }
        .map_err(|e| self.fault(desc.name, e))?;
        self.named(out, desc.name)
    }
    pub fn heap(&self, size: u64, align: u64, flags: D3D12_HEAP_FLAGS) -> Result<ID3D12Heap> {
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: size,
            Properties: D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            Alignment: align,
            Flags: flags | D3D12_HEAP_FLAG_CREATE_NOT_ZEROED,
        };
        let mut out = None::<ID3D12Heap>;
        self.count();
        // SAFETY: The description outlives the call, which writes `out`.
        unsafe { self.device.0.CreateHeap(&desc, &mut out) }.map_err(|e| self.fault("heap", e))?;
        out.ok_or_else(|| Error::invalid("no heap came back"))
    }
    fn named(&self, resource: Option<ID3D12Resource>, name: &str) -> Result<ID3D12Resource> {
        let resource =
            resource.ok_or_else(|| Error::invalid(format!("{name}: nothing came back")))?;
        // SAFETY: The string outlives the call, which copies it.
        unsafe { resource.SetName(&HSTRING::from(name)) }.map_err(|e| self.fault(name, e))?;
        Ok(resource)
    }
}

pub fn resource_desc(desc: &TextureDesc) -> Result<D3D12_RESOURCE_DESC> {
    let formats = formats(desc.format)
        .ok_or_else(|| Error::unsupported(format!("{}: {:?}", desc.name, desc.format)))?;
    let mut flags = D3D12_RESOURCE_FLAG_NONE;
    if desc.uses.contains(TextureUse::COLOR) {
        flags |= D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
    }
    if desc.uses.contains(TextureUse::DEPTH) {
        flags |= D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        if !desc
            .uses
            .intersects(TextureUse::SAMPLED | TextureUse::PIXEL_INPUT)
        {
            flags |= D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE
        }
    }
    if desc.uses.contains(TextureUse::STORAGE_WRITE) {
        flags |= D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
    }
    let (dimension, depth) = match desc.shape {
        Shape::Volume { depth } => (D3D12_RESOURCE_DIMENSION_TEXTURE3D, depth),
        _ => (D3D12_RESOURCE_DIMENSION_TEXTURE2D, desc.layers),
    };
    Ok(D3D12_RESOURCE_DESC {
        Dimension: dimension,
        Alignment: 0,
        Width: desc.size[0] as u64,
        Height: desc.size[1],
        DepthOrArraySize: depth as u16,
        MipLevels: desc.mips as u16,
        Format: formats.memory,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: desc.samples,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: flags,
    })
}
fn newer(d: &D3D12_RESOURCE_DESC) -> D3D12_RESOURCE_DESC1 {
    D3D12_RESOURCE_DESC1 {
        Dimension: d.Dimension,
        Alignment: d.Alignment,
        Width: d.Width,
        Height: d.Height,
        DepthOrArraySize: d.DepthOrArraySize,
        MipLevels: d.MipLevels,
        Format: d.Format,
        SampleDesc: d.SampleDesc,
        Layout: d.Layout,
        Flags: d.Flags,
        SamplerFeedbackMipRegion: Default::default(),
    }
}
// Zero for colour and for depth, which is far away. Only this one is fast.
fn clear_value(desc: &TextureDesc) -> Option<D3D12_CLEAR_VALUE> {
    let format = formats(desc.format)?.target;
    let drawn = desc.uses.intersects(TextureUse::COLOR | TextureUse::DEPTH);
    drawn.then(|| D3D12_CLEAR_VALUE {
        Format: format,
        ..Default::default()
    })
}

pub struct Places {
    free: Vec<(u32, u32)>,
}
impl Places {
    pub fn new(size: u32) -> Self {
        Self {
            free: vec![(0, size)],
        }
    }
    pub fn take(&mut self, count: u32) -> Result<u32> {
        let at = self.free.iter().position(|f| f.1 >= count);
        let at = at.ok_or_else(|| Error::OutOfMemory("descriptors".into()))?;
        let (start, size) = self.free[at];
        if size == count {
            self.free.remove(at);
        } else {
            self.free[at] = (start + count, size - count)
        }
        Ok(start)
    }
    pub fn give(&mut self, start: u32, count: u32) {
        if count == 0 {
            return;
        }
        let at = self.free.partition_point(|f| f.0 < start);
        self.free.insert(at, (start, count));
        if at + 1 < self.free.len() && start + count == self.free[at + 1].0 {
            self.free[at].1 += self.free.remove(at + 1).1
        }
        if at > 0 && self.free[at - 1].0 + self.free[at - 1].1 == start {
            self.free[at - 1].1 += self.free.remove(at).1
        }
    }
}

pub struct Descriptors {
    pub heap: Shared<ID3D12DescriptorHeap>,
    pub places: Places,
    step: usize,
    visible: bool,
}
impl Descriptors {
    pub fn new(core: &Core, kind: D3D12_DESCRIPTOR_HEAP_TYPE, size: u32) -> Result<Self> {
        let visible = kind == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: kind,
            NumDescriptors: size,
            Flags: if visible {
                D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE
            } else {
                D3D12_DESCRIPTOR_HEAP_FLAG_NONE
            },
            NodeMask: 0,
        };
        core.count();
        // SAFETY: The description outlives the call.
        let (heap, step) = unsafe {
            let heap = core
                .device
                .0
                .CreateDescriptorHeap(&desc)
                .map_err(|e| core.fault("descriptors", e))?;
            (
                heap,
                core.device.0.GetDescriptorHandleIncrementSize(kind) as usize,
            )
        };
        Ok(Self {
            heap: Shared(heap),
            places: Places::new(size),
            step,
            visible,
        })
    }
    pub fn cpu(&self, at: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: Returns an address.
        let start = unsafe { self.heap.0.GetCPUDescriptorHandleForHeapStart() };
        D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: start.ptr + at as usize * self.step,
        }
    }
    pub fn gpu(&self, at: u32) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        assert!(self.visible);
        // SAFETY: Returns an address of a shader visible heap.
        let start = unsafe { self.heap.0.GetGPUDescriptorHandleForHeapStart() };
        D3D12_GPU_DESCRIPTOR_HANDLE {
            ptr: start.ptr + (at as usize * self.step) as u64,
        }
    }
}

pub struct Chunk {
    pub resource: Shared<ID3D12Resource>,
    pub address: u64,
    at: Shared<*mut u8>,
    size: u64,
    used: u64,
}
impl Chunk {
    pub fn new(core: &Core, size: u64) -> Result<Self> {
        let resource = core.buffer(
            "upload",
            size,
            D3D12_HEAP_TYPE_UPLOAD,
            D3D12_RESOURCE_FLAG_NONE,
        )?;
        let mut at = std::ptr::null_mut();
        // SAFETY: An upload buffer may stay mapped for its whole life.
        unsafe { resource.Map(0, None, Some(&mut at)) }.map_err(|e| core.fault("upload", e))?;
        Ok(Self {
            // SAFETY: Returns the address of a buffer.
            address: unsafe { resource.GetGPUVirtualAddress() },
            resource: Shared(resource),
            at: Shared(at.cast()),
            size,
            used: 0,
        })
    }
    pub fn reset(&mut self) {
        self.used = 0
    }
    pub fn take(&mut self, size: u64, align: u64) -> Option<u64> {
        let start = self.used.next_multiple_of(align);
        (start + size <= self.size).then(|| {
            self.used = start + size;
            start
        })
    }
    pub fn write(&self, offset: u64, bytes: &[u8]) {
        assert!(offset + bytes.len() as u64 <= self.size);
        // SAFETY: The range is inside of the mapping, and `take` gave it to this
        // caller alone.
        unsafe {
            let to = self.at.0.add(offset as usize);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len())
        }
    }
}

#[derive(Default)]
pub struct Arena(Vec<Chunk>);
impl Arena {
    const CHUNK: u64 = 4 << 20;

    pub fn new(core: &Core) -> Result<Self> {
        Ok(Self(vec![Chunk::new(core, Self::CHUNK)?]))
    }
    pub fn reset(&mut self) {
        self.0.iter_mut().for_each(Chunk::reset)
    }
    pub fn take(
        &mut self,
        core: &Core,
        size: u64,
        align: u64,
        fill: impl FnOnce(&Chunk, u64),
    ) -> Result<(&Chunk, u64)> {
        let known = self.0.iter_mut().enumerate();
        let mut found = known.filter_map(|(i, c)| Some((i, c.take(size, align)?)));
        let (i, at) = match found.next() {
            Some(place) => place,
            None => {
                let mut c = Chunk::new(core, size.next_multiple_of(Self::CHUNK))?;
                let at = c.take(size, align).unwrap();
                self.0.push(c);
                (self.0.len() - 1, at)
            }
        };
        let c = &self.0[i];
        fill(c, at);
        Ok((c, at))
    }
}

// Each list fills its own page: a locked instruction would empty the write buffers of upload
// memory.
pub struct Page {
    pub address: u64,
    at: Shared<*mut u8>,
    used: u64,
    end: u64,
}
impl Page {
    pub const SIZE: u64 = 64 << 10;

    pub fn of(c: &Chunk, from: u64) -> Self {
        Self {
            address: c.address,
            at: Shared(c.at.0),
            used: from,
            end: from + Self::SIZE,
        }
    }
    pub fn put(&mut self, bytes: &[u8], align: u64) -> Option<u64> {
        let start = self.used.next_multiple_of(align);
        let end = start + bytes.len() as u64;
        (end <= self.end).then(|| {
            self.used = end;
            // SAFETY: The page is a part of a mapping, and this list alone has it.
            unsafe {
                let to = self.at.0.add(start as usize);
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len())
            }
            start
        })
    }
}

pub fn write_rows(c: &Chunk, at: u64, pitch: u32, row: u32, distance: u32, bytes: &[u8]) {
    for (i, line) in bytes.chunks(distance as usize).enumerate() {
        c.write(at + i as u64 * pitch as u64, &line[..row as usize])
    }
}
