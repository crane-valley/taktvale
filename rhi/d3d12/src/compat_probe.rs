//! Direct D3D12 backend for the offline Fir Creek compatibility probe.
use crate::{
    Options,
    objects::{Heap, SAMPLED, Texture, address, mesh_buffer, upload_buffer, viewport},
    platform::Platform,
    queue::{Lifetime, Queue},
    resource::{buffer, transition},
    transfer,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{mem::ManuallyDrop, ops::Range};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_POINTLIST, Direct3D12::*, Dxgi::Common::*,
};

mod controls;
mod pipeline;
use pipeline::Pipeline;

include!(concat!(env!("OUT_DIR"), "/compat_shaders.rs"));

const WIDTH: u32 = 256;
const STRIDE: u32 = 36;
const INSTANCE_STRIDE: u32 = 64;
const INSTANCES: u32 = 3;
const FIRST_INSTANCE: u32 = 1;

pub struct Draw<'a> {
    pub page: &'a [u8],
    pub vertices: Range<u64>,
    pub indices: Range<u64>,
    pub instances: &'a [u8],
    pub height: u32,
}

#[derive(Clone, Copy)]
pub enum Format {
    Bc3Srgb,
    Bc5,
    Bc3,
    Rgb9e5,
}

impl Format {
    fn dxgi(self) -> DXGI_FORMAT {
        match self {
            Self::Bc3Srgb => DXGI_FORMAT_BC3_UNORM_SRGB,
            Self::Bc5 => DXGI_FORMAT_BC5_UNORM,
            Self::Bc3 => DXGI_FORMAT_BC3_UNORM,
            Self::Rgb9e5 => DXGI_FORMAT_R9G9B9E5_SHAREDEXP,
        }
    }
}

pub struct Image<'a> {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    /// One tightly packed complete mip chain per layer.
    pub layers: &'a [&'a [u8]],
}

pub struct ImageReadback {
    pub bytes: Vec<u8>,
    pub samples: Vec<[f32; 4]>,
}

pub struct Device {
    inner: Lifetime<Owned>,
    warnings: u64,
}

struct Owned {
    fetch: Pipeline,
    sample: Pipeline,
    gradient: Pipeline,
    hardware: Pipeline,
    controlled: Pipeline,
    masks: Pipeline,
    pending: Option<Pending>,
}

struct Pending {
    _heaps: Vec<Heap>,
    _resources: Vec<ID3D12Resource>,
    texture_readback: Option<transfer::Readback>,
    shader_readback: Option<(ID3D12Resource, usize)>,
}

impl Device {
    pub fn open(options: Options) -> Result<Self> {
        let platform = Platform::open(options)?;
        let queue = Queue::new(&platform.device)?;
        let fetch = Pipeline::fetch(&platform.device)?;
        let sample = Pipeline::sample(&platform.device)?;
        let gradient = Pipeline::gradient(&platform.device)?;
        let hardware = Pipeline::coverage(&platform.device, true)?;
        let controlled = Pipeline::coverage(&platform.device, false)?;
        let masks = Pipeline::masks(&platform.device)?;
        let warnings = platform.check_messages()?;
        Ok(Self {
            inner: Lifetime {
                platform,
                queue: ManuallyDrop::new(queue),
                resources: ManuallyDrop::new(Owned {
                    fetch,
                    sample,
                    gradient,
                    hardware,
                    controlled,
                    masks,
                    pending: None,
                }),
            },
            warnings,
        })
    }

    pub fn report(&self) -> Result<Value> {
        Ok(json!({
            "adapter": self.inner.platform.describe()?,
            "compiler": {
                "fetch": serde_json::from_str::<Value>(FETCH_IDENTITY)?,
                "sample": serde_json::from_str::<Value>(SAMPLE_IDENTITY)?,
                "gradient": serde_json::from_str::<Value>(GRADIENT_IDENTITY)?,
                "coverage": serde_json::from_str::<Value>(COVERAGE_IDENTITY)?,
            },
            "warnings": self.warnings,
        }))
    }

    pub fn draw(&mut self, draw: &Draw<'_>) -> Result<Vec<u8>> {
        let lengths = draw.validate()?;
        let inner = &mut self.inner;
        let device = &inner.platform.device;
        let resources = &mut *inner.resources;
        let slot = inner.queue.start()?;
        let page = mesh_buffer(device, slot, draw.page)?;
        let instance = mesh_buffer(device, slot, draw.instances)?;
        let mut extent = [0; 256];
        extent[..16].copy_from_slice(
            [WIDTH as f32, draw.height as f32, 0., 0.]
                .map(f32::to_le_bytes)
                .as_flattened(),
        );
        let constant = upload_buffer(device, &extent)?;
        let mut desc = Texture::image(DXGI_FORMAT_R32G32B32A32_UINT, [WIDTH, draw.height]);
        desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        let target = render_target(device, desc)?;
        let heap = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1)?;
        let rtv = heap.cpu(0);
        let list = &slot.list;
        viewport(list, [WIDTH, draw.height]);
        // SAFETY: The pipeline declares these IA layouts and the matching uint
        // RTV. CPU bounds checks cover the views, draws and instance range.
        // Pending retains the heaps and allocations through queue retirement.
        unsafe {
            device.CreateRenderTargetView(&target.raw, None, rtv);
            list.SetGraphicsRootSignature(&resources.fetch.root);
            list.SetPipelineState(&resources.fetch.state);
            list.SetGraphicsRootConstantBufferView(0, address(&constant));
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_POINTLIST);
            list.IASetVertexBuffers(
                0,
                Some(&[
                    D3D12_VERTEX_BUFFER_VIEW {
                        BufferLocation: address(&page) + draw.vertices.start,
                        SizeInBytes: lengths.vertices,
                        StrideInBytes: STRIDE,
                    },
                    D3D12_VERTEX_BUFFER_VIEW {
                        BufferLocation: address(&instance),
                        SizeInBytes: draw.instances.len() as u32,
                        StrideInBytes: INSTANCE_STRIDE,
                    },
                ]),
            );
            list.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: address(&page) + draw.indices.start,
                SizeInBytes: lengths.indices,
                Format: DXGI_FORMAT_R32_UINT,
            }));
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.ClearRenderTargetView(rtv, &[0.; 4], None);
            list.DrawIndexedInstanced(lengths.indices / 4, INSTANCES, 0, 0, FIRST_INSTANCE);
        }
        transition(
            list,
            &target.raw,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        let texture_readback = transfer::readback(device, list, &target.raw, 0, 1)?;
        let (bytes, _) = self.complete(Pending {
            _heaps: vec![heap],
            _resources: vec![page, instance, constant, target.raw],
            texture_readback: Some(texture_readback),
            shader_readback: None,
        })?;
        Ok(bytes)
    }

    pub fn texture(&mut self, image: &Image<'_>) -> Result<ImageReadback> {
        let layers = image.validate()?;
        let mut desc = Texture::image(image.format.dxgi(), [image.width, image.height]);
        desc.MipLevels = image.mips as u16;
        desc.DepthOrArraySize = layers as u16;
        let subresources = layers * image.mips;
        let byte_count = subresources as usize * 16 * 16;
        let inner = &mut self.inner;
        let device = &inner.platform.device;
        let resources = &mut *inner.resources;
        let slot = inner.queue.start()?;
        let target = Texture::new(device, desc, D3D12_RESOURCE_STATE_COPY_DEST, None)?;
        let mut offset = 0;
        for data in image.layers {
            let upload =
                transfer::upload(device, &slot.list, &target.raw, offset, image.mips, data)?;
            slot.uploads.push(upload);
            offset += image.mips;
        }
        let output = ShaderOutput::new(device, byte_count)?;
        let heap = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1)?;
        target.srv(device, heap.cpu(0), true);
        let list = &slot.list;
        transition(list, &target.raw, D3D12_RESOURCE_STATE_COPY_DEST, SAMPLED);
        output.dispatch(list, &resources.sample, &heap, 0, [image.mips, layers, 1]);
        transition(list, &target.raw, SAMPLED, D3D12_RESOURCE_STATE_COPY_SOURCE);
        let texture_readback = transfer::readback(device, list, &target.raw, 0, subresources)?;
        let (bytes, sampled) = self.complete(Pending {
            _heaps: vec![heap],
            _resources: vec![target.raw, output.gpu],
            texture_readback: Some(texture_readback),
            shader_readback: Some((output.staging, byte_count)),
        })?;
        let samples = sampled
            .as_chunks::<16>()
            .0
            .iter()
            .map(|sample| {
                let words = sample.as_chunks::<4>().0;
                std::array::from_fn(|channel| f32::from_le_bytes(words[channel]))
            })
            .collect();
        Ok(ImageReadback { bytes, samples })
    }

    fn complete(&mut self, pending: Pending) -> Result<(Vec<u8>, Vec<u8>)> {
        let inner = &mut self.inner;
        ensure!(
            inner.resources.pending.is_none(),
            "Previous probe did not retire"
        );
        inner.resources.pending = Some(pending);
        let index = inner.queue.index();
        inner.queue.submit()?;
        inner
            .queue
            .retire(&inner.platform, index)?
            .context("Missing probe fence")?;
        let pending = inner
            .resources
            .pending
            .take()
            .context("Missing probe readback")?;
        self.warnings += inner.platform.check_messages()?;
        // The successful queue retirement covers both copies, and
        // resources remain owned here until the reads complete.
        let bytes = match pending.texture_readback {
            // SAFETY: The texture copy retired on the direct queue.
            Some(readback) => unsafe { readback.packed()? },
            None => Vec::new(),
        };
        let sampled = match pending.shader_readback {
            // SAFETY: The copy initialized exactly the requested byte range
            // in this matching readback buffer, and the fence has retired.
            Some((buffer, len)) => unsafe { transfer::packed_buffer(&buffer, len)? },
            None => Vec::new(),
        };
        Ok((bytes, sampled))
    }
}

fn render_target(device: &ID3D12Device, desc: D3D12_RESOURCE_DESC) -> Result<Texture> {
    let clear = D3D12_CLEAR_VALUE {
        Format: desc.Format,
        Anonymous: D3D12_CLEAR_VALUE_0 { Color: [0.; 4] },
    };
    Texture::new(
        device,
        desc,
        D3D12_RESOURCE_STATE_RENDER_TARGET,
        Some(&clear),
    )
}

struct ShaderOutput {
    gpu: ID3D12Resource,
    staging: ID3D12Resource,
    bytes: u64,
}

impl ShaderOutput {
    fn new(device: &ID3D12Device, count: usize) -> Result<Self> {
        let bytes = count as u64;
        let gpu = buffer(
            device,
            bytes,
            D3D12_HEAP_TYPE_DEFAULT,
            // The first dispatch promotes the fresh buffer from COMMON to UAV.
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        )?;
        let staging = buffer(
            device,
            bytes,
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_FLAG_NONE,
        )?;
        Ok(Self {
            gpu,
            staging,
            bytes,
        })
    }

    fn dispatch(
        &self,
        list: &ID3D12GraphicsCommandList,
        pipeline: &Pipeline,
        heap: &Heap,
        view: u32,
        [x, y, z]: [u32; 3],
    ) {
        // SAFETY: Private callers bind the live texture SRV matching this
        // pipeline and dispatch the fixed WGSL grid. Naga lowers the output to
        // a RWByteAddressBuffer. The grid covers its allocation exactly.
        unsafe {
            list.SetComputeRootSignature(&pipeline.root);
            list.SetPipelineState(&pipeline.state);
            list.SetDescriptorHeaps(&[Some(heap.raw.clone())]);
            list.SetComputeRootDescriptorTable(0, heap.gpu(view));
            list.SetComputeRootUnorderedAccessView(1, address(&self.gpu));
            list.Dispatch(x, y, z);
        }
        transition(
            list,
            &self.gpu,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        // SAFETY: Both buffers have self.bytes bytes in matching copy states.
        unsafe { list.CopyBufferRegion(&self.staging, 0, &self.gpu, 0, self.bytes) };
    }
}

struct Lengths {
    vertices: u32,
    indices: u32,
}

impl Draw<'_> {
    fn validate(&self) -> Result<Lengths> {
        let view = |range: &Range<u64>, stride: u32| -> Result<&[u8]> {
            ensure!(
                range.start.is_multiple_of(4),
                "Misaligned probe buffer view"
            );
            let bytes = self
                .page
                .get(usize::try_from(range.start)?..usize::try_from(range.end)?)
                .filter(|slice| !slice.is_empty() && slice.len().is_multiple_of(stride as usize))
                .context("Invalid probe buffer view")?;
            Ok(bytes)
        };
        let vertices = view(&self.vertices, STRIDE)?;
        let indices = view(&self.indices, 4)?;
        let count = u32::try_from(vertices.len())? / STRIDE;
        ensure!(
            self.height > 0 && self.height <= D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION,
            "Invalid probe target height"
        );
        ensure!(
            count.div_ceil(WIDTH) * INSTANCES <= self.height,
            "Probe target has insufficient room for the indexed vertices"
        );
        ensure!(
            self.instances.len() == ((FIRST_INSTANCE + INSTANCES) * INSTANCE_STRIDE) as usize,
            "Invalid probe instance buffer"
        );
        ensure!(
            indices
                .as_chunks::<4>()
                .0
                .iter()
                .all(|bytes| u32::from_le_bytes(*bytes) < count),
            "Probe index out of bounds"
        );
        Ok(Lengths {
            vertices: u32::try_from(vertices.len())?,
            indices: u32::try_from(indices.len())?,
        })
    }
}

impl Image<'_> {
    fn validate(&self) -> Result<u32> {
        let layers = u32::try_from(self.layers.len())?;
        let max = self.width.max(self.height);
        ensure!(
            self.width > 0
                && self.height > 0
                && max <= D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION
                && (1..=max.ilog2() + 1).contains(&self.mips)
                && (1..=D3D12_REQ_TEXTURE2D_ARRAY_AXIS_DIMENSION).contains(&layers),
            "Invalid probe texture dimensions"
        );
        Ok(layers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_draw_ranges_and_target_are_checked_before_recording() {
        let mut page = [0; 44];
        page[40] = 1;
        let mut draw = Draw {
            page: &page,
            vertices: 4..40,
            indices: 40..44,
            instances: &[0; 256],
            height: 3,
        };
        assert!(draw.validate().is_err());
        let mut valid = page;
        valid[40] = 0;
        draw.page = &valid;
        assert!(draw.validate().is_ok());
        draw.height = 2;
        assert!(draw.validate().is_err());
        draw.height = 3;
        draw.indices.end = 48;
        assert!(draw.validate().is_err());
    }

    #[test]
    fn image_arrays_reject_empty_layers_and_excess_mips() {
        let layer: &[u8] = &[];
        let mut image = Image {
            format: Format::Bc5,
            width: 32,
            height: 16,
            mips: 6,
            layers: &[layer; 2],
        };
        assert_eq!(image.validate().unwrap(), 2);
        image.mips = 7;
        assert!(image.validate().is_err());
        image.mips = 6;
        image.layers = &[];
        assert!(image.validate().is_err());
    }
}
