use super::format::Formats;
use std::mem::ManuallyDrop;
use taktvale_gpu::{Access, TextureDesc, TextureUse};
use windows::Win32::Graphics::Direct3D12::*;

const SAMPLED: Access = Access::sampled(taktvale_gpu::Stages::GRAPHICS)
    .with(Access::SAMPLED_COMPUTE)
    .with(Access::PIXEL_INPUT);
const STORAGE: Access =
    Access::storage(taktvale_gpu::Stages::GRAPHICS).with(Access::STORAGE_COMPUTE);

fn borrowed(resource: &ID3D12Resource) -> ManuallyDrop<Option<ID3D12Resource>> {
    // SAFETY: Both have the layout of one interface pointer. The copy is never
    // dropped and the barrier call returns before `resource` goes away.
    unsafe { std::mem::transmute_copy(resource) }
}

fn sync(access: Access) -> D3D12_BARRIER_SYNC {
    if access.contains(Access::EXTERNAL) {
        return D3D12_BARRIER_SYNC_ALL;
    }
    let mut out = D3D12_BARRIER_SYNC_NONE;
    let vertex = Access::SAMPLED_VERTEX | Access::STORAGE_VERTEX | Access::VERTEX;
    let pixel = Access::SAMPLED_FRAGMENT | Access::STORAGE_FRAGMENT | Access::PIXEL_INPUT;
    let compute = Access::SAMPLED_COMPUTE | Access::STORAGE_COMPUTE | Access::STORAGE_WRITE;
    let depth = Access::DEPTH_READ | Access::DEPTH_WRITE;
    for (part, bit) in [
        (vertex, D3D12_BARRIER_SYNC_VERTEX_SHADING),
        (pixel, D3D12_BARRIER_SYNC_PIXEL_SHADING),
        (compute, D3D12_BARRIER_SYNC_COMPUTE_SHADING),
        (Access::CONSTANT, D3D12_BARRIER_SYNC_ALL_SHADING),
        (Access::INDEX, D3D12_BARRIER_SYNC_INDEX_INPUT),
        (Access::INDIRECT, D3D12_BARRIER_SYNC_EXECUTE_INDIRECT),
        (
            Access::COPY_SOURCE | Access::COPY_TARGET,
            D3D12_BARRIER_SYNC_COPY,
        ),
        (depth, D3D12_BARRIER_SYNC_DEPTH_STENCIL),
        (Access::COLOR, D3D12_BARRIER_SYNC_RENDER_TARGET),
        (Access::RESOLVE, D3D12_BARRIER_SYNC_RESOLVE),
    ] {
        if access.intersects(part) {
            out |= bit
        }
    }
    out
}
fn touch(access: Access) -> D3D12_BARRIER_ACCESS {
    if access.contains(Access::EXTERNAL) {
        return D3D12_BARRIER_ACCESS_COMMON;
    }
    let mut out = D3D12_BARRIER_ACCESS_COMMON;
    for (part, bit) in [
        (SAMPLED | STORAGE, D3D12_BARRIER_ACCESS_SHADER_RESOURCE),
        (Access::CONSTANT, D3D12_BARRIER_ACCESS_CONSTANT_BUFFER),
        (Access::VERTEX, D3D12_BARRIER_ACCESS_VERTEX_BUFFER),
        (Access::INDEX, D3D12_BARRIER_ACCESS_INDEX_BUFFER),
        (Access::INDIRECT, D3D12_BARRIER_ACCESS_INDIRECT_ARGUMENT),
        (Access::COPY_SOURCE, D3D12_BARRIER_ACCESS_COPY_SOURCE),
        (Access::COPY_TARGET, D3D12_BARRIER_ACCESS_COPY_DEST),
        (Access::DEPTH_READ, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_READ),
        (
            Access::DEPTH_WRITE,
            D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE,
        ),
        (Access::COLOR, D3D12_BARRIER_ACCESS_RENDER_TARGET),
        (Access::RESOLVE, D3D12_BARRIER_ACCESS_RESOLVE_DEST),
        (Access::STORAGE_WRITE, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS),
    ] {
        if access.intersects(part) {
            out |= bit
        }
    }
    if access.is_empty() {
        D3D12_BARRIER_ACCESS_NO_ACCESS
    } else {
        out
    }
}
/// Where enhanced barriers have brought a texture.
pub fn layout(access: Access) -> D3D12_BARRIER_LAYOUT {
    match access {
        Access::NONE => D3D12_BARRIER_LAYOUT_UNDEFINED,
        Access::COLOR => D3D12_BARRIER_LAYOUT_RENDER_TARGET,
        Access::DEPTH_WRITE => D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE,
        Access::DEPTH_READ => D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_READ,
        Access::COPY_SOURCE => D3D12_BARRIER_LAYOUT_COPY_SOURCE,
        Access::COPY_TARGET => D3D12_BARRIER_LAYOUT_COPY_DEST,
        Access::RESOLVE => D3D12_BARRIER_LAYOUT_RESOLVE_DEST,
        Access::STORAGE_WRITE => D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
        Access::EXTERNAL => D3D12_BARRIER_LAYOUT_COMMON,
        a if a.contains(Access::DEPTH_READ) => D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_GENERIC_READ,
        _ => D3D12_BARRIER_LAYOUT_SHADER_RESOURCE,
    }
}
type Stop = (
    D3D12_BARRIER_SYNC,
    D3D12_BARRIER_ACCESS,
    D3D12_BARRIER_LAYOUT,
);
fn stop(access: Access) -> Stop {
    (sync(access), touch(access), layout(access))
}

// A descriptor table names more stages than one barrier does, and the older
// states have to cover the table.
const ALL_SHADERS: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0,
);
/// Where the older barriers have brought a resource.
pub fn states(access: Access) -> D3D12_RESOURCE_STATES {
    let mut out = D3D12_RESOURCE_STATE_COMMON;
    let pixel = Access::SAMPLED_FRAGMENT | Access::STORAGE_FRAGMENT | Access::PIXEL_INPUT;
    let others = (SAMPLED | STORAGE).without(pixel);
    for (part, state) in [
        (pixel, ALL_SHADERS),
        (others, ALL_SHADERS),
        (
            Access::CONSTANT | Access::VERTEX,
            D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
        ),
        (Access::INDEX, D3D12_RESOURCE_STATE_INDEX_BUFFER),
        (Access::INDIRECT, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT),
        (Access::COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_SOURCE),
        (Access::COPY_TARGET, D3D12_RESOURCE_STATE_COPY_DEST),
        (Access::DEPTH_READ, D3D12_RESOURCE_STATE_DEPTH_READ),
        (Access::DEPTH_WRITE, D3D12_RESOURCE_STATE_DEPTH_WRITE),
        (Access::COLOR, D3D12_RESOURCE_STATE_RENDER_TARGET),
        (Access::RESOLVE, D3D12_RESOURCE_STATE_RESOLVE_DEST),
        (Access::STORAGE_WRITE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
    ] {
        if access.intersects(part) {
            out |= state
        }
    }
    out
}

// The access in which the old content is thrown away. What can be an attachment
// is discarded as one and as nothing else, and a resolve or a write of a
// shader counts as a use of content.
pub fn born(uses: TextureUse, after: Access) -> Access {
    let hides = [Access::RESOLVE, Access::STORAGE_WRITE, Access::EXTERNAL].contains(&after);
    match uses {
        u if hides && u.contains(TextureUse::COLOR) => Access::COLOR,
        u if hides && u.contains(TextureUse::DEPTH) => Access::DEPTH_WRITE,
        _ => after,
    }
}

// Direct3D orders attachment writes to one pixel by itself.
fn ordered(before: Access, after: Access) -> bool {
    before == after && [Access::COLOR, Access::DEPTH_WRITE].contains(&before)
}

#[derive(Clone, Copy)]
pub struct Part {
    pub mips: (u32, u32),
    pub layers: (u32, u32),
}

#[derive(Default)]
pub struct Batch {
    global: Vec<D3D12_GLOBAL_BARRIER>,
    textures: Vec<D3D12_TEXTURE_BARRIER>,
    buffers: Vec<D3D12_BUFFER_BARRIER>,
    later: Vec<D3D12_TEXTURE_BARRIER>,
}

impl Batch {
    pub fn buffer(&mut self, resource: &ID3D12Resource, before: Access, after: Access) {
        self.buffers.push(D3D12_BUFFER_BARRIER {
            SyncBefore: sync(before),
            SyncAfter: sync(after),
            AccessBefore: touch(before),
            AccessAfter: touch(after),
            pResource: borrowed(resource),
            Offset: 0,
            Size: u64::MAX,
        })
    }
    pub fn texture(
        &mut self,
        resource: &ID3D12Resource,
        planes: u32,
        part: Part,
        before: Access,
        after: Access,
    ) {
        if (before, after) == (Access::NONE, Access::RESOLVE) {
            let drawn = TextureUse::COLOR;
            return self.begin(resource, (planes, drawn), part, (before, before), after);
        }
        if !ordered(before, after) {
            let flags = D3D12_TEXTURE_BARRIER_FLAG_NONE;
            self.push(resource, planes, part, stop(before), stop(after), flags)
        }
    }
    pub fn samples(&mut self, resource: &ID3D12Resource, part: Part, resolved: bool) {
        let drawn = stop(Access::COLOR);
        let read = (
            D3D12_BARRIER_SYNC_RESOLVE,
            D3D12_BARRIER_ACCESS_RESOLVE_SOURCE,
            D3D12_BARRIER_LAYOUT_RESOLVE_SOURCE,
        );
        let (from, to) = if resolved {
            (read, drawn)
        } else {
            (drawn, read)
        };
        self.push(resource, 1, part, from, to, D3D12_TEXTURE_BARRIER_FLAG_NONE)
    }
    pub fn common(&mut self, resource: &ID3D12Resource, planes: u32, part: Part, after: Access) {
        let from = (
            D3D12_BARRIER_SYNC_NONE,
            D3D12_BARRIER_ACCESS_NO_ACCESS,
            D3D12_BARRIER_LAYOUT_COMMON,
        );
        self.push(
            resource,
            planes,
            part,
            from,
            stop(after),
            D3D12_TEXTURE_BARRIER_FLAG_NONE,
        )
    }
    pub fn present(&mut self, resource: &ID3D12Resource, before: Access) {
        self.textures.push(D3D12_TEXTURE_BARRIER {
            SyncBefore: sync(before),
            SyncAfter: D3D12_BARRIER_SYNC_NONE,
            AccessBefore: touch(before),
            AccessAfter: D3D12_BARRIER_ACCESS_NO_ACCESS,
            LayoutBefore: layout(before),
            LayoutAfter: D3D12_BARRIER_LAYOUT_PRESENT,
            pResource: borrowed(resource),
            Subresources: range(
                1,
                Part {
                    mips: (0, 1),
                    layers: (0, 1),
                },
            ),
            Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
        })
    }
    // `others` still uses the memory. A global barrier writes its caches back
    // before the texture is born in the same place.
    pub fn begin(
        &mut self,
        resource: &ID3D12Resource,
        (planes, uses): (u32, TextureUse),
        part: Part,
        (before, others): (Access, Access),
        after: Access,
    ) {
        let all = before | others;
        if others.writes() {
            let writes = |a: Access| Access::WRITES.without(Access::WRITES.without(a));
            self.global.push(D3D12_GLOBAL_BARRIER {
                SyncBefore: sync(writes(others)),
                SyncAfter: sync(after),
                AccessBefore: touch(writes(others)),
                AccessAfter: touch(after),
            })
        }
        let from = (
            sync(all),
            D3D12_BARRIER_ACCESS_NO_ACCESS,
            D3D12_BARRIER_LAYOUT_UNDEFINED,
        );
        let first = born(uses, after);
        self.push(
            resource,
            planes,
            part,
            from,
            stop(first),
            D3D12_TEXTURE_BARRIER_FLAG_DISCARD,
        );
        if first != after {
            let known = self.textures.len();
            self.texture(resource, planes, part, first, after);
            self.later.extend(self.textures.drain(known..))
        }
    }
    fn push(
        &mut self,
        resource: &ID3D12Resource,
        planes: u32,
        part: Part,
        from: Stop,
        to: Stop,
        flags: D3D12_TEXTURE_BARRIER_FLAGS,
    ) {
        self.textures.push(D3D12_TEXTURE_BARRIER {
            SyncBefore: from.0,
            SyncAfter: to.0,
            AccessBefore: from.1,
            AccessAfter: to.1,
            LayoutBefore: from.2,
            LayoutAfter: to.2,
            pResource: borrowed(resource),
            Subresources: range(planes, part),
            Flags: flags,
        })
    }
    pub fn record(&self, list: &ID3D12GraphicsCommandList7) {
        let mut groups = vec![];
        let mut add = |kind, count: usize, all| {
            if count > 0 {
                groups.push(D3D12_BARRIER_GROUP {
                    Type: kind,
                    NumBarriers: count as u32,
                    Anonymous: all,
                })
            }
        };
        let global = D3D12_BARRIER_GROUP_0 {
            pGlobalBarriers: self.global.as_ptr(),
        };
        add(D3D12_BARRIER_TYPE_GLOBAL, self.global.len(), global);
        let textures = D3D12_BARRIER_GROUP_0 {
            pTextureBarriers: self.textures.as_ptr(),
        };
        add(D3D12_BARRIER_TYPE_TEXTURE, self.textures.len(), textures);
        let buffers = D3D12_BARRIER_GROUP_0 {
            pBufferBarriers: self.buffers.as_ptr(),
        };
        add(D3D12_BARRIER_TYPE_BUFFER, self.buffers.len(), buffers);
        if !groups.is_empty() {
            // SAFETY: The groups point into `self`, which outlives the call.
            unsafe { list.Barrier(&groups) }
        }
        if !self.later.is_empty() {
            let group = D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_TEXTURE,
                NumBarriers: self.later.len() as u32,
                Anonymous: D3D12_BARRIER_GROUP_0 {
                    pTextureBarriers: self.later.as_ptr(),
                },
            };
            // SAFETY: As above.
            unsafe { list.Barrier(&[group]) }
        }
    }
}

fn range(planes: u32, part: Part) -> D3D12_BARRIER_SUBRESOURCE_RANGE {
    D3D12_BARRIER_SUBRESOURCE_RANGE {
        IndexOrFirstMipLevel: part.mips.0,
        NumMipLevels: part.mips.1,
        FirstArraySlice: part.layers.0,
        NumArraySlices: part.layers.1,
        FirstPlane: 0,
        NumPlanes: planes,
    }
}

#[derive(Default)]
pub struct OldBatch(Vec<D3D12_RESOURCE_BARRIER>);

impl OldBatch {
    pub fn change(
        &mut self,
        resource: &ID3D12Resource,
        subresource: u32,
        before: D3D12_RESOURCE_STATES,
        after: D3D12_RESOURCE_STATES,
    ) {
        if before == after {
            if before == D3D12_RESOURCE_STATE_UNORDERED_ACCESS {
                let wait = D3D12_RESOURCE_UAV_BARRIER {
                    pResource: borrowed(resource),
                };
                self.0.push(D3D12_RESOURCE_BARRIER {
                    Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                    Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                    Anonymous: D3D12_RESOURCE_BARRIER_0 {
                        UAV: ManuallyDrop::new(wait),
                    },
                })
            }
            return;
        }
        let change = D3D12_RESOURCE_TRANSITION_BARRIER {
            pResource: borrowed(resource),
            Subresource: subresource,
            StateBefore: before,
            StateAfter: after,
        };
        self.0.push(D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: ManuallyDrop::new(change),
            },
        })
    }
    pub fn texture(
        &mut self,
        resource: &ID3D12Resource,
        (desc, formats): (&TextureDesc, Formats),
        part: Part,
        before: D3D12_RESOURCE_STATES,
        after: D3D12_RESOURCE_STATES,
    ) {
        if part.mips == (0, desc.mips) && part.layers == (0, desc.layers) {
            return self.change(
                resource,
                D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                before,
                after,
            );
        }
        for plane in 0..formats.planes {
            for layer in part.layers.0..part.layers.0 + part.layers.1 {
                for mip in part.mips.0..part.mips.0 + part.mips.1 {
                    let index = mip + (layer + plane * desc.layers) * desc.mips;
                    self.change(resource, index, before, after)
                }
            }
        }
    }
    pub fn begin(&mut self, resource: &ID3D12Resource) {
        let alias = D3D12_RESOURCE_ALIASING_BARRIER {
            pResourceBefore: ManuallyDrop::new(None),
            pResourceAfter: borrowed(resource),
        };
        self.0.push(D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Aliasing: ManuallyDrop::new(alias),
            },
        })
    }
    pub fn record(&self, list: &ID3D12GraphicsCommandList4) {
        if !self.0.is_empty() {
            // SAFETY: Every resource is alive during the call.
            unsafe { list.ResourceBarrier(&self.0) }
        }
    }
}
