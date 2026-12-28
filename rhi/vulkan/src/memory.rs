use crate::{
    format::format,
    gpu::{Gpu, SetPool, fault, lock},
};
use ash::vk;
use std::{collections::HashMap, sync::Arc};
use taktvale_gpu::*;

const BLOCK: u64 = 64 << 20;
const CHUNK: u64 = 4 << 20;

#[derive(Debug)]
struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    fn take(&mut self, size: u64, align: u64) -> Option<u64> {
        let fits = |&(at, n): &(u64, u64)| at.next_multiple_of(align) + size <= at + n;
        let gaps = self.0.iter().enumerate().filter(|(_, r)| fits(r));
        let (i, &(at, n)) = gaps.min_by_key(|(_, r)| r.1)?;
        let from = at.next_multiple_of(align);
        let rest = [(at, from - at), (from + size, at + n - from - size)];
        self.0.splice(i..=i, rest.into_iter().filter(|r| r.1 > 0));
        Some(from)
    }
    fn give(&mut self, at: u64, size: u64) {
        let i = self.0.partition_point(|r| r.0 < at);
        self.0.insert(i, (at, size));
        if i + 1 < self.0.len() && at + size == self.0[i + 1].0 {
            self.0[i].1 += self.0.remove(i + 1).1
        }
        if i > 0 && self.0[i - 1].0 + self.0[i - 1].1 == at {
            self.0[i - 1].1 += self.0.remove(i).1
        }
    }
}

/// Buffers and images never share a block, so the granularity between them
/// never matters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Content {
    Buffers,
    Images,
    Mapped,
}

#[derive(Clone, Copy)]
pub struct Pointer(*mut u8);
// SAFETY: The address of mapped memory. Whoever writes through it owns the part
// that it writes.
unsafe impl Send for Pointer {}
// SAFETY: As above.
unsafe impl Sync for Pointer {}

struct Block {
    memory: vk::DeviceMemory,
    size: u64,
    free: Ranges,
    mapped: Option<Pointer>,
}

pub struct Place {
    pub memory: vk::DeviceMemory,
    pub offset: u64,
    size: u64,
    kind: (u32, Content),
    alone: bool,
    mapped: Option<Pointer>,
}

pub struct Memory {
    blocks: HashMap<(u32, Content), Vec<Block>>,
    sizes: Vec<u64>,
    pub used: u64,
}

impl Memory {
    pub fn new(types: &vk::PhysicalDeviceMemoryProperties) -> Self {
        let types = types.memory_types_as_slice().iter().map(|t| {
            let heap = types.memory_heaps[t.heap_index as usize].size;
            BLOCK.min((heap / 8).next_power_of_two())
        });
        Self {
            blocks: HashMap::new(),
            sizes: types.collect(),
            used: 0,
        }
    }
    fn give(&mut self, device: &ash::Device, p: &Place) {
        let blocks = self.blocks.entry(p.kind).or_default();
        let empty = |b: &Block| b.free.0 == [(0, b.size)];
        let gone = if p.alone {
            Some((p.memory, p.size))
        } else {
            let at = blocks.iter().position(|b| b.memory == p.memory).unwrap();
            blocks[at].free.give(p.offset, p.size);
            let spare = blocks.iter().filter(|b| empty(b)).count();
            (empty(&blocks[at]) && spare > 1).then(|| {
                let b = blocks.swap_remove(at);
                (b.memory, b.size)
            })
        };
        if let Some((memory, size)) = gone {
            self.used -= size;
            // SAFETY: Nothing lies in this memory any more.
            unsafe { device.free_memory(memory, None) }
        }
    }
    pub fn clear(&mut self, device: &ash::Device) {
        for b in self.blocks.drain().flat_map(|b| b.1) {
            // SAFETY: The device is about to go, and everything in it has gone.
            unsafe { device.free_memory(b.memory, None) }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Device,
    Upload,
    Readback,
}

impl Gpu {
    /// The first type in the order of the device, which puts the plainest first.
    fn memory_type(&self, bits: u32, side: Side) -> Result<u32> {
        use vk::MemoryPropertyFlags as Flag;
        let wishes: &[Flag] = match side {
            Side::Device => &[Flag::DEVICE_LOCAL, Flag::empty()],
            Side::Upload => &[Flag::from_raw(
                Flag::HOST_VISIBLE.as_raw() | Flag::HOST_COHERENT.as_raw(),
            )],
            Side::Readback => &[
                Flag::from_raw(
                    Flag::HOST_VISIBLE.as_raw()
                        | Flag::HOST_COHERENT.as_raw()
                        | Flag::HOST_CACHED.as_raw(),
                ),
                Flag::from_raw(Flag::HOST_VISIBLE.as_raw() | Flag::HOST_COHERENT.as_raw()),
            ],
        };
        let types = self.known.memory.memory_types_as_slice();
        let unfit = Flag::LAZILY_ALLOCATED | Flag::PROTECTED;
        let find = |wish: &Flag| {
            types.iter().enumerate().position(|(i, t)| {
                let flags = t.property_flags;
                bits & 1 << i != 0 && flags.contains(*wish) && !flags.intersects(unfit)
            })
        };
        wishes
            .iter()
            .find_map(find)
            .map(|i| i as u32)
            .ok_or_else(|| Error::unsupported(format!("no memory for {side:?}")))
    }

    fn allocate(
        &self,
        kind: u32,
        size: u64,
        mapped: bool,
        owner: Option<vk::MemoryDedicatedAllocateInfo>,
    ) -> Result<(vk::DeviceMemory, Option<Pointer>)> {
        let mut info = vk::MemoryAllocateInfo::default()
            .allocation_size(size)
            .memory_type_index(kind);
        let mut owner = owner;
        if let Some(owner) = &mut owner {
            info = info.push_next(owner)
        }
        self.count();
        // SAFETY: The structures outlive the call. Memory stays mapped until it
        // is freed.
        unsafe {
            let memory = self
                .device
                .allocate_memory(&info, None)
                .map_err(|e| fault("memory", e))?;
            if !mapped {
                return Ok((memory, None));
            }
            match self
                .device
                .map_memory(memory, 0, vk::WHOLE_SIZE, Default::default())
            {
                Ok(at) => Ok((memory, Some(Pointer(at.cast())))),
                Err(e) => {
                    self.device.free_memory(memory, None);
                    Err(fault("memory", e))
                }
            }
        }
    }
    pub fn place(
        &self,
        needs: &vk::MemoryRequirements,
        kind: (u32, Content),
        owner: Option<vk::MemoryDedicatedAllocateInfo>,
    ) -> Result<Place> {
        let mapped = kind.1 == Content::Mapped;
        let memory = &mut *lock(&self.memory);
        let whole = memory.sizes[kind.0 as usize];
        if owner.is_some() || needs.size > whole / 2 {
            let (raw, pointer) = self.allocate(kind.0, needs.size, mapped, owner)?;
            memory.used += needs.size;
            return Ok(Place {
                memory: raw,
                offset: 0,
                size: needs.size,
                kind,
                alone: true,
                mapped: pointer,
            });
        }
        let blocks = memory.blocks.entry(kind).or_default();
        let mut taken = blocks.iter_mut().find_map(|b| {
            Some((
                b.free.take(needs.size, needs.alignment)?,
                b.memory,
                b.mapped,
            ))
        });
        if taken.is_none() {
            let (raw, pointer) = self.allocate(kind.0, whole, mapped, None)?;
            memory.used += whole;
            let mut free = Ranges(vec![(0, whole)]);
            taken = free
                .take(needs.size, needs.alignment)
                .map(|at| (at, raw, pointer));
            blocks.push(Block {
                memory: raw,
                size: whole,
                free,
                mapped: pointer,
            })
        }
        let (offset, raw, pointer) = taken.ok_or_else(|| Error::OutOfMemory("block".into()))?;
        Ok(Place {
            memory: raw,
            offset,
            size: needs.size,
            kind,
            alone: false,
            mapped: pointer.map(|p| Pointer(p.0.wrapping_add(offset as usize))),
        })
    }
    fn give(&self, place: &Place) {
        lock(&self.memory).give(&self.device, place)
    }
}

pub struct Room {
    gpu: Arc<Gpu>,
    pub raw: vk::Buffer,
    pub size: u64,
    place: Place,
}

impl Room {
    pub fn new(
        gpu: &Arc<Gpu>,
        name: &str,
        size: u64,
        usage: vk::BufferUsageFlags,
        side: Side,
    ) -> Result<Self> {
        let info = vk::BufferCreateInfo::default().size(size).usage(usage);
        gpu.count();
        // SAFETY: The structure outlives the call. The buffer is bound once, to
        // memory of a type that it accepts, before anybody sees it.
        unsafe {
            let raw = gpu
                .device
                .create_buffer(&info, None)
                .map_err(|e| fault(name, e))?;
            gpu.name(raw, name);
            let needs = gpu.device.get_buffer_memory_requirements(raw);
            let content = if side == Side::Device {
                Content::Buffers
            } else {
                Content::Mapped
            };
            let place = gpu
                .memory_type(needs.memory_type_bits, side)
                .and_then(|kind| gpu.place(&needs, (kind, content), None));
            let bound =
                place.and_then(
                    |p| match gpu.device.bind_buffer_memory(raw, p.memory, p.offset) {
                        Ok(()) => Ok(p),
                        Err(e) => {
                            gpu.give(&p);
                            Err(fault(name, e))
                        }
                    },
                );
            match bound {
                Ok(place) => Ok(Self {
                    gpu: gpu.clone(),
                    raw,
                    size,
                    place,
                }),
                Err(e) => {
                    gpu.device.destroy_buffer(raw, None);
                    Err(e.at(name))
                }
            }
        }
    }
    pub fn of(gpu: &Arc<Gpu>, desc: &BufferDesc, loaded: bool) -> Result<Self> {
        use vk::BufferUsageFlags as Flag;
        let table = [
            (BufferUse::CONSTANT, Flag::UNIFORM_BUFFER),
            (BufferUse::STORAGE, Flag::STORAGE_BUFFER),
            (BufferUse::STORAGE_WRITE, Flag::STORAGE_BUFFER),
            (BufferUse::VERTEX, Flag::VERTEX_BUFFER),
            (BufferUse::INDEX, Flag::INDEX_BUFFER),
            (BufferUse::INDIRECT, Flag::INDIRECT_BUFFER),
            (BufferUse::COPY_SOURCE, Flag::TRANSFER_SRC),
            (BufferUse::COPY_TARGET, Flag::TRANSFER_DST),
        ];
        let mut usage = Flag::empty();
        for (ours, theirs) in table {
            if desc.uses.contains(ours) {
                usage |= theirs
            }
        }
        if loaded {
            usage |= Flag::TRANSFER_DST
        }
        Self::new(gpu, desc.name, desc.size, usage, Side::Device)
    }

    pub fn write(&self, at: u64, bytes: &[u8]) {
        let to = self.place.mapped.expect("mapped memory");
        assert!(at + bytes.len() as u64 <= self.size);
        // SAFETY: The range was just checked. Nobody else has this part of the
        // buffer, and the GPU is done with it.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.0.add(at as usize), bytes.len()) }
    }
    pub fn write_rows(&self, at: u64, row: u32, given: u32, bytes: &[u8]) {
        if row == given {
            return self.write(at, bytes);
        }
        for (y, from) in (0..).zip(bytes.chunks(given as usize)) {
            self.write(at + y * row as u64, &from[..row as usize])
        }
    }
    pub fn bytes(&self, size: u64) -> Vec<u8> {
        let from = self.place.mapped.expect("mapped memory");
        assert!(size <= self.size);
        // SAFETY: The range was just checked, and the copy into it is done.
        unsafe { std::slice::from_raw_parts(from.0, size as usize) }.to_vec()
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        // SAFETY: Whoever drops it has waited for the last submission that used it.
        unsafe { self.gpu.device.destroy_buffer(self.raw, None) }
        self.gpu.give(&self.place)
    }
}

pub struct Heap {
    gpu: Arc<Gpu>,
    pub place: Place,
}
impl Heap {
    pub fn new(gpu: &Arc<Gpu>, kind: u32, size: u64, align: u64) -> Result<Self> {
        let needs = vk::MemoryRequirements {
            size,
            alignment: align,
            memory_type_bits: 1 << kind,
        };
        Ok(Self {
            gpu: gpu.clone(),
            place: gpu.place(&needs, (kind, Content::Images), None)?,
        })
    }
}
impl Drop for Heap {
    fn drop(&mut self) {
        self.gpu.give(&self.place)
    }
}

enum Under {
    Nothing,
    Own(Place),
    Shared(#[allow(dead_code)] Arc<Heap>),
}

pub struct Image {
    gpu: Arc<Gpu>,
    pub raw: vk::Image,
    under: Under,
}

impl Image {
    pub fn bare(gpu: &Arc<Gpu>, desc: &TextureDesc, more: vk::ImageUsageFlags) -> Result<Self> {
        use vk::ImageUsageFlags as Flag;
        let table = [
            (TextureUse::SAMPLED, Flag::SAMPLED),
            (TextureUse::PIXEL_INPUT, Flag::INPUT_ATTACHMENT),
            (TextureUse::COLOR, Flag::COLOR_ATTACHMENT),
            (TextureUse::DEPTH, Flag::DEPTH_STENCIL_ATTACHMENT),
            (TextureUse::COPY_SOURCE, Flag::TRANSFER_SRC),
            (TextureUse::COPY_TARGET, Flag::TRANSFER_DST),
            (TextureUse::STORAGE_WRITE, Flag::STORAGE),
        ];
        let mut usage = more;
        for (ours, theirs) in table {
            if desc.uses.contains(ours) {
                usage |= theirs
            }
        }
        let (kind, depth) = match desc.shape {
            Shape::Volume { depth } => (vk::ImageType::TYPE_3D, depth),
            _ => (vk::ImageType::TYPE_2D, 1),
        };
        let flags = if desc.shape == Shape::Cube {
            vk::ImageCreateFlags::CUBE_COMPATIBLE
        } else {
            Default::default()
        };
        let info = vk::ImageCreateInfo::default()
            .flags(flags)
            .image_type(kind)
            .format(format(desc.format))
            .extent(vk::Extent3D {
                width: desc.size[0],
                height: desc.size[1],
                depth,
            })
            .mip_levels(desc.mips)
            .array_layers(desc.layers)
            .samples(vk::SampleCountFlags::from_raw(desc.samples))
            .usage(usage);
        gpu.count();
        // SAFETY: The structure outlives the call.
        let raw = unsafe { gpu.device.create_image(&info, None) };
        let raw = raw.map_err(|e| fault(desc.name, e))?;
        gpu.name(raw, desc.name);
        Ok(Self {
            gpu: gpu.clone(),
            raw,
            under: Under::Nothing,
        })
    }
    pub fn needs(&self) -> (vk::MemoryRequirements, bool) {
        let mut alone = vk::MemoryDedicatedRequirements::default();
        let mut needs = vk::MemoryRequirements2::default().push_next(&mut alone);
        let info = vk::ImageMemoryRequirementsInfo2::default().image(self.raw);
        // SAFETY: The structures outlive the call, which fills them.
        unsafe {
            self.gpu
                .device
                .get_image_memory_requirements2(&info, &mut needs)
        };
        let needs = needs.memory_requirements;
        let wanted = alone.prefers_dedicated_allocation | alone.requires_dedicated_allocation;
        (needs, wanted != 0)
    }
    fn bind(&mut self, memory: vk::DeviceMemory, offset: u64) -> Result<()> {
        // SAFETY: An image is bound once, to memory that meets its needs.
        unsafe { self.gpu.device.bind_image_memory(self.raw, memory, offset) }
            .map_err(|e| fault("image memory", e))
    }
    pub fn new(gpu: &Arc<Gpu>, desc: &TextureDesc, more: vk::ImageUsageFlags) -> Result<Self> {
        let mut image = Self::bare(gpu, desc, more)?;
        let (needs, alone) = image.needs();
        let owner = vk::MemoryDedicatedAllocateInfo::default().image(image.raw);
        let place = gpu
            .memory_type(needs.memory_type_bits, Side::Device)
            .and_then(|kind| gpu.place(&needs, (kind, Content::Images), alone.then_some(owner)))
            .map_err(|e| e.at(desc.name))?;
        let (memory, offset) = (place.memory, place.offset);
        image.under = Under::Own(place);
        image.bind(memory, offset)?;
        Ok(image)
    }
    pub fn share(&mut self, heap: &Arc<Heap>, offset: u64) -> Result<()> {
        self.under = Under::Shared(heap.clone());
        self.bind(heap.place.memory, heap.place.offset + offset)
    }
    pub fn device_type(&self, bits: u32) -> Result<u32> {
        self.gpu.memory_type(bits, Side::Device)
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: Whoever drops it has waited for the last submission that used it.
        unsafe { self.gpu.device.destroy_image(self.raw, None) }
        if let Under::Own(place) = &self.under {
            self.gpu.give(place)
        }
    }
}

struct Chunk {
    room: Room,
    used: u64,
    pool: Option<SetPool>,
    sets: HashMap<u64, vk::DescriptorSet>,
}

pub struct Arena {
    chunks: Vec<Chunk>,
}

pub const RANGE: u64 = 256;

impl Arena {
    pub fn new(gpu: &Arc<Gpu>) -> Result<Self> {
        let mut arena = Self { chunks: vec![] };
        arena.grow(gpu, CHUNK)?;
        Ok(arena)
    }
    fn grow(&mut self, gpu: &Arc<Gpu>, size: u64) -> Result<()> {
        let usage = vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::UNIFORM_BUFFER;
        self.chunks.push(Chunk {
            room: Room::new(gpu, "arena", size, usage, Side::Upload)?,
            used: 0,
            pool: None,
            sets: HashMap::new(),
        });
        Ok(())
    }
    pub fn reset(&mut self) {
        for c in &mut self.chunks {
            c.used = 0
        }
    }
    fn chunk(&mut self, gpu: &Arc<Gpu>, size: u64, align: u64) -> Result<(usize, u64)> {
        let fits = |c: &Chunk| c.used.next_multiple_of(align) + size <= c.room.size;
        let at = match self.chunks.iter().position(fits) {
            Some(at) => at,
            None => {
                self.grow(gpu, size.max(CHUNK))?;
                self.chunks.len() - 1
            }
        };
        let c = &mut self.chunks[at];
        let from = c.used.next_multiple_of(align);
        c.used = from + size;
        Ok((at, from))
    }
    pub fn take(
        &mut self,
        gpu: &Arc<Gpu>,
        size: u64,
        write: impl FnOnce(&Room, u64),
    ) -> Result<(vk::Buffer, u64)> {
        let (at, from) = self.chunk(gpu, size, 16)?;
        let room = &self.chunks[at].room;
        write(room, from);
        Ok((room.raw, from))
    }
    /// A page with a set for `size` bytes, `old` itself where that has room.
    pub fn page(
        &mut self,
        gpu: &Arc<Gpu>,
        layout: vk::DescriptorSetLayout,
        old: Option<Page>,
        size: u64,
        align: u64,
    ) -> Result<Page> {
        let size = size.next_multiple_of(RANGE);
        let fits = |p: &Page| p.used.next_multiple_of(align) + size <= p.end;
        let mut page = match old.filter(fits) {
            Some(page) => page,
            None => {
                let whole = size.max(Page::SIZE);
                let (chunk, from) = self.chunk(gpu, whole, align)?;
                Page {
                    at: self.chunks[chunk].room.place.mapped.expect("mapped memory"),
                    chunk,
                    used: from,
                    end: from + whole,
                    sets: vec![],
                }
            }
        };
        let set = self.set(gpu, layout, page.chunk, size)?;
        page.sets.push((size, set));
        Ok(page)
    }
    fn set(
        &mut self,
        gpu: &Arc<Gpu>,
        layout: vk::DescriptorSetLayout,
        chunk: usize,
        size: u64,
    ) -> Result<vk::DescriptorSet> {
        let c = &mut self.chunks[chunk];
        if let Some(set) = c.sets.get(&size) {
            return Ok(*set);
        }
        let kind = vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC;
        let most = gpu.known.support.limits.constant_range;
        let most = most.div_ceil(RANGE as u32);
        // SAFETY: The structures outlive the calls. The set is new, so nothing
        // uses it yet, and it lives as long as the chunk that it points to.
        let set = unsafe {
            let pool = match &c.pool {
                Some(p) => p.raw,
                None => {
                    let sizes = [vk::DescriptorPoolSize {
                        ty: kind,
                        descriptor_count: most,
                    }];
                    let info = vk::DescriptorPoolCreateInfo::default()
                        .max_sets(most)
                        .pool_sizes(&sizes);
                    let made = gpu.device.create_descriptor_pool(&info, None);
                    c.pool.insert(SetPool::new(gpu, "arena", made)?).raw
                }
            };
            let info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(std::slice::from_ref(&layout));
            gpu.count();
            let set = gpu
                .device
                .allocate_descriptor_sets(&info)
                .map_err(|e| fault("arena", e))?[0];
            let part = [vk::DescriptorBufferInfo {
                buffer: c.room.raw,
                offset: 0,
                range: size,
            }];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(set)
                .descriptor_type(kind)
                .buffer_info(&part);
            gpu.device.update_descriptor_sets(&[write], &[]);
            set
        };
        c.sets.insert(size, set);
        Ok(set)
    }
}

/// A part of an arena that one list fills on its own, without a lock.
pub struct Page {
    at: Pointer,
    chunk: usize,
    used: u64,
    end: u64,
    sets: Vec<(u64, vk::DescriptorSet)>,
}
impl Page {
    const SIZE: u64 = 64 << 10;

    pub fn put(&mut self, bytes: &[u8], align: u64) -> Option<(vk::DescriptorSet, u32)> {
        let size = (bytes.len() as u64).next_multiple_of(RANGE);
        let set = self.sets.iter().find(|s| s.0 == size)?.1;
        let start = self.used.next_multiple_of(align);
        (start + size <= self.end).then(|| {
            self.used = start + size;
            // SAFETY: The page is a part of a mapping, and this list alone has it.
            unsafe {
                let to = self.at.0.add(start as usize);
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len())
            }
            (set, start as u32)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_given_back_joins_its_neighbours() {
        let mut r = Ranges(vec![(0, 1000)]);
        let a = r.take(100, 1).unwrap();
        let b = r.take(100, 256).unwrap();
        let c = r.take(50, 1).unwrap();
        assert_eq!((a, b, c), (0, 256, 100), "the smallest gap comes first");
        r.give(a, 100);
        r.give(c, 50);
        assert_eq!(r.0, [(0, 256), (356, 644)]);
        r.give(b, 100);
        assert_eq!(r.0, [(0, 1000)]);
        assert_eq!(r.take(1001, 1), None);
    }
}
