//! A checked character book and frame-local articulation inputs.
use super::{ARTICULATE, STRIDE, ScopedStage, pipeline, retire};
use crate::{
    IN_FLIGHT, objects,
    queue::Slot,
    resource::{buffer, transition},
};
use anyhow::{Context, Result, ensure};
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::Direct3D12::*;

#[cfg(test)]
mod tests;

const JOINT: usize = 112;
const TILE: u32 = 128;
const MAX_TILES: usize = 65_535;
const MAX_JOINTS: usize = 4_096;
const MAX_BYTES: u32 = 64 << 20;

/// One 112-byte record per joint, followed separately by one u32 joint
/// index per group of up to 128 vertices. All fields are little-endian.
#[derive(Clone, Copy, Default)]
pub struct Pose<'a> {
    pub joints: &'a [u8],
    pub tiles: &'a [u8],
}

struct Parts(Vec<(u32, u32)>);

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

impl Parts {
    fn new(book: &[u8], spans: &[(u32, u32)]) -> Result<Self> {
        ensure!(
            book.len() <= MAX_BYTES as usize && book.len().is_multiple_of(4),
            "Invalid character book size"
        );
        ensure!(
            (1..=512).contains(&spans.len()),
            "Invalid character part count"
        );
        let mut parts = spans.to_vec();
        parts.sort_unstable();
        let mut begin = 0;
        let words = (book.len() / 4) as u32;
        for &(first, count) in &parts {
            // Each part stores packed points, then absolute word indices.
            ensure!(
                first > begin
                    && first <= words
                    && (first - begin).is_multiple_of(4)
                    && count != 0
                    && count.is_multiple_of(3)
                    && count <= words - first,
                "Invalid character part range"
            );
            let end = first + count;
            for index in book[first as usize * 4..end as usize * 4]
                .as_chunks::<4>()
                .0
            {
                let at = word(index);
                ensure!(
                    at >= begin && at < first && (at - begin).is_multiple_of(4),
                    "Invalid character index"
                );
                ensure!(
                    book[at as usize * 4 + 7] < 4,
                    "Invalid character palette index"
                );
            }
            begin = end;
        }
        ensure!(begin == words, "Trailing character data");
        Ok(Self(parts))
    }

    fn validate(&self, pose: Pose<'_>) -> Result<u32> {
        let (joints, rest) = pose.joints.as_chunks::<JOINT>();
        ensure!(
            rest.is_empty() && (1..=MAX_JOINTS).contains(&joints.len()),
            "Invalid joint buffer"
        );
        let (tiles, rest) = pose.tiles.as_chunks::<4>();
        ensure!(
            rest.is_empty() && (1..=MAX_TILES).contains(&tiles.len()),
            "Invalid tile buffer"
        );
        let (mut vertex, mut block) = (0, 0);
        for (i, joint) in joints.iter().enumerate() {
            let (first, count) = (word(joint), word(&joint[8..]));
            ensure!(
                self.0.binary_search(&(first, count)).is_ok()
                    && word(&joint[4..]) == vertex
                    && word(&joint[12..]) == block,
                "Invalid joint offsets"
            );
            ensure!(
                joint[16..96]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|v| f32::from_bits(word(v)).is_finite()),
                "Non-finite joint"
            );
            ensure!(
                count <= MAX_BYTES / STRIDE - vertex,
                "Character vertex budget exceeded"
            );
            vertex += count;
            let end = block + count.div_ceil(TILE);
            let slice = tiles
                .get(block as usize..end as usize)
                .context("Short joint tile list")?;
            ensure!(
                slice.iter().all(|id| word(id) == i as u32),
                "Invalid joint tile"
            );
            block = end;
        }
        ensure!(block as usize == tiles.len(), "Trailing joint tiles");
        Ok(vertex * STRIDE)
    }
}

fn root(device: &ID3D12Device) -> Result<ID3D12RootSignature> {
    let binding = |kind, register| D3D12_ROOT_PARAMETER {
        ParameterType: kind,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR {
                ShaderRegister: register,
                RegisterSpace: 1,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let parameters = [
        binding(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
        binding(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
        binding(D3D12_ROOT_PARAMETER_TYPE_SRV, 2),
        binding(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
    ];
    pipeline::signature(
        device,
        &D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            ..Default::default()
        },
    )
}

#[derive(Default)]
struct Storage {
    buffer: Option<ID3D12Resource>,
    capacity: u32,
}

impl Storage {
    fn reserve(
        &mut self,
        device: &ID3D12Device,
        bytes: u32,
        upload: bool,
    ) -> Result<&ID3D12Resource> {
        if self.capacity < bytes {
            let capacity = bytes.next_power_of_two().max(65536);
            let (heap, state, flags) = if upload {
                (
                    D3D12_HEAP_TYPE_UPLOAD,
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                    D3D12_RESOURCE_FLAG_NONE,
                )
            } else {
                (
                    D3D12_HEAP_TYPE_DEFAULT,
                    D3D12_RESOURCE_STATE_COMMON,
                    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                )
            };
            self.buffer = Some(buffer(device, u64::from(capacity), heap, state, flags)?);
            self.capacity = capacity;
        }
        self.buffer.as_ref().context("Missing character buffer")
    }
}

pub(super) struct Rig {
    parts: Parts,
    book: ID3D12Resource,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    joints: [Storage; IN_FLIGHT],
    posed: Storage,
}

pub(super) struct Work {
    vertices: D3D12_VERTEX_BUFFER_VIEW,
    joints: u64,
    tiles: u64,
    groups: u32,
}

impl Rig {
    pub(super) fn new(
        device: &ID3D12Device,
        slot: &mut Slot,
        book: &[u8],
        spans: &[(u32, u32)],
    ) -> Result<Self> {
        let parts = Parts::new(book, spans)?;
        let root = root(device)?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(root.clone())),
            CS: pipeline::bytecode(ARTICULATE),
            ..Default::default()
        };
        // SAFETY: The root signature and embedded DXIL cover this synchronous call.
        let pipeline = unsafe { device.CreateComputePipelineState(&desc) };
        drop(ManuallyDrop::into_inner(desc.pRootSignature));
        let pipeline = pipeline.context("Create character pipeline")?;
        let book = objects::mesh_buffer(device, slot, book)?;
        transition(
            &slot.list,
            &book,
            D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER | D3D12_RESOURCE_STATE_INDEX_BUFFER,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        );
        Ok(Self {
            parts,
            book,
            root,
            pipeline,
            joints: std::array::from_fn(|_| Storage::default()),
            posed: Storage::default(),
        })
    }

    pub(super) fn prepare(
        &mut self,
        device: &ID3D12Device,
        i: usize,
        pose: Pose<'_>,
    ) -> Result<Work> {
        let size = self.parts.validate(pose)?;
        let bytes = (pose.joints.len() + pose.tiles.len()) as u32;
        let input = self.joints[i].reserve(device, bytes, true)?;
        objects::write_frame(input, &[pose.joints, pose.tiles])?;
        let joints = objects::address(input);
        let output = self.posed.reserve(device, size, false)?;
        Ok(Work {
            joints,
            tiles: joints + pose.joints.len() as u64,
            groups: (pose.tiles.len() / 4) as u32,
            vertices: D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: objects::address(output),
                SizeInBytes: size,
                StrideInBytes: STRIDE,
            },
        })
    }

    pub(super) fn dispatch(&self, slot: &mut Slot, work: Work) -> D3D12_VERTEX_BUFFER_VIEW {
        let output = self
            .posed
            .buffer
            .as_ref()
            .expect("Prepared character vertices");
        // A single direct queue consumes the vertices before the next frame
        // can overwrite them. Keep older allocations alive across growth.
        slot.uploads.push(output.clone());
        let list = &slot.list;
        transition(
            list,
            output,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        );
        // SAFETY: Parts::validate checks all root-buffer indirections and
        // disjoint output intervals. The input slot retired before its write.
        unsafe {
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRootShaderResourceView(0, objects::address(&self.book));
            list.SetComputeRootShaderResourceView(1, work.joints);
            list.SetComputeRootShaderResourceView(2, work.tiles);
            list.SetComputeRootUnorderedAccessView(3, work.vertices.BufferLocation);
            list.Dispatch(work.groups, 1, 1);
        }
        transition(
            list,
            output,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
        );
        work.vertices
    }
}

impl ScopedStage<'_> {
    /// Diagnostic only. Wait for one dispatch and read back the 40-byte
    /// vertices. Normal rendering keeps the posed geometry on the GPU.
    pub fn read_pose(&mut self, pose: Pose<'_>) -> Result<Vec<u8>> {
        let inner = &mut self.0;
        let r = &mut *inner.resources;
        ensure!(r.usable, "Stage session interrupted");
        let i = inner.queue.index();
        retire(
            &mut inner.queue,
            &inner.platform,
            i,
            &mut r.timings,
            r.targets.sampling,
            r.posed[i],
        )?;
        let rig = r.rig.as_mut().context("Stage requires a character book")?;
        let work = rig.prepare(&inner.platform.device, i, pose)?;
        let bytes = work.vertices.SizeInBytes;
        let dest = buffer(
            &inner.platform.device,
            u64::from(bytes),
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_FLAG_NONE,
        )?;
        r.usable = false;
        let slot = inner.queue.start()?;
        rig.dispatch(slot, work);
        let output = rig
            .posed
            .buffer
            .as_ref()
            .expect("Dispatched character buffer");
        transition(
            &slot.list,
            output,
            D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        slot.uploads.push(dest.clone());
        // SAFETY: All dispatch outputs were checked for complete, disjoint
        // coverage. The slot retains both buffers until this copy retires.
        unsafe {
            slot.list
                .CopyBufferRegion(&dest, 0, output, 0, u64::from(bytes))
        };
        let fence = inner.queue.submit()?;
        let receipt = inner.queue.retire(&inner.platform, i)?;
        ensure!(
            receipt.is_some_and(|(v, _)| v == fence),
            "Incomplete pose readback"
        );
        r.usable = true;
        // SAFETY: The checked fence covers exactly the initialized range.
        unsafe { crate::transfer::packed_buffer(&dest, bytes as usize) }
    }
}
