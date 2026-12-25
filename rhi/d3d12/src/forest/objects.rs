//! Resources for immediate D3D12 command recording.
#[cfg(any(feature = "forest", feature = "compat-probe"))]
use crate::transfer;
use crate::{
    queue::Slot,
    resource::{allocate, buffer, transition},
};
use anyhow::{Context, Result, ensure};
use std::{ffi::c_void, ptr, time::Instant};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

#[cfg(feature = "forest")]
#[path = "scene/page_stage.rs"]
mod page_stage;
#[cfg(feature = "forest")]
pub(crate) use page_stage::PageStage;

#[cfg(any(feature = "forest", feature = "compat-probe"))]
pub(super) const SAMPLED: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(
    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0,
);

pub(super) struct Heap {
    pub raw: ID3D12DescriptorHeap,
    count: u32,
    step: u32,
    first: D3D12_CPU_DESCRIPTOR_HANDLE,
    base: Option<D3D12_GPU_DESCRIPTOR_HANDLE>,
}
impl Heap {
    pub fn new(
        device: &ID3D12Device,
        kind: D3D12_DESCRIPTOR_HEAP_TYPE,
        count: u32,
    ) -> Result<Self> {
        let visible = kind == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        ensure!(count > 0, "Empty descriptor heap");
        // SAFETY: Only a CBV/SRV/UAV heap is shader-visible. All handles below
        // are derived from the correct heap type using the device-specific stride.
        unsafe {
            let raw: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: count,
                    Flags: if visible {
                        D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE
                    } else {
                        D3D12_DESCRIPTOR_HEAP_FLAG_NONE
                    },
                    NodeMask: 0,
                })?;
            let step = device.GetDescriptorHandleIncrementSize(kind);
            let first = raw.GetCPUDescriptorHandleForHeapStart();
            let base = visible.then(|| raw.GetGPUDescriptorHandleForHeapStart());
            Ok(Self {
                raw,
                count,
                step,
                first,
                base,
            })
        }
    }
    pub fn cpu(&self, i: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        assert!(i < self.count);
        D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.first.ptr + self.step as usize * i as usize,
        }
    }
    pub fn gpu(&self, i: u32) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        assert!(i < self.count);
        D3D12_GPU_DESCRIPTOR_HANDLE {
            ptr: self.base.expect("Shader-visible heap").ptr + u64::from(self.step) * u64::from(i),
        }
    }
}

pub(super) struct Texture {
    pub raw: ID3D12Resource,
    pub desc: D3D12_RESOURCE_DESC,
}

impl Texture {
    pub fn image(format: DXGI_FORMAT, [width, height]: [u32; 2]) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(width),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        }
    }
    pub fn new(
        device: &ID3D12Device,
        desc: D3D12_RESOURCE_DESC,
        state: D3D12_RESOURCE_STATES,
        clear: Option<&D3D12_CLEAR_VALUE>,
    ) -> Result<Self> {
        let raw = allocate(device, D3D12_HEAP_TYPE_DEFAULT, &desc, state, clear)?;
        Ok(Self { raw, desc })
    }
    #[cfg(any(feature = "forest", feature = "compat-probe"))]
    pub fn sampled(
        device: &ID3D12Device,
        slot: &mut Slot,
        desc: D3D12_RESOURCE_DESC,
        bytes: &[u8],
    ) -> Result<Self> {
        Self::new(device, desc, D3D12_RESOURCE_STATE_COPY_DEST, None)?
            .sampled_with(slot, |texture, slot| texture.upload(device, slot, bytes))
    }
    #[cfg(any(feature = "forest", feature = "compat-probe"))]
    pub fn sampled_with(
        self,
        slot: &mut Slot,
        copy: impl FnOnce(&Self, &mut Slot) -> Result<()>,
    ) -> Result<Self> {
        copy(&self, slot)?;
        transition(
            &slot.list,
            &self.raw,
            D3D12_RESOURCE_STATE_COPY_DEST,
            SAMPLED,
        );
        Ok(self)
    }
    #[cfg(any(feature = "forest", feature = "compat-probe"))]
    pub fn upload(&self, device: &ID3D12Device, slot: &mut Slot, bytes: &[u8]) -> Result<()> {
        let layers = if self.desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D {
            1
        } else {
            self.desc.DepthOrArraySize
        };
        let count = u32::from(layers) * u32::from(self.desc.MipLevels);
        slot.uploads.push(transfer::upload(
            device, &slot.list, &self.raw, 0, count, bytes,
        )?);
        Ok(())
    }
    #[cfg(any(feature = "forest", feature = "stage"))]
    pub fn depth(device: &ID3D12Device, size: [u32; 2], slices: u16, samples: u32) -> Result<Self> {
        let mut desc = Self::image(DXGI_FORMAT_R32_TYPELESS, size);
        desc.DepthOrArraySize = slices;
        desc.SampleDesc.Count = samples;
        desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        Self::new(
            device,
            desc,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
            Some(&D3D12_CLEAR_VALUE {
                Format: DXGI_FORMAT_D32_FLOAT,
                Anonymous: D3D12_CLEAR_VALUE_0 {
                    DepthStencil: D3D12_DEPTH_STENCIL_VALUE {
                        Depth: 1.,
                        Stencil: 0,
                    },
                },
            }),
        )
    }
    #[cfg(any(feature = "forest", feature = "stage"))]
    pub fn dsv(
        &self,
        device: &ID3D12Device,
        handle: D3D12_CPU_DESCRIPTOR_HANDLE,
        layer: u32,
        readonly: bool,
    ) {
        assert!(layer < u32::from(self.desc.DepthOrArraySize));
        let mut view = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT,
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            Flags: if readonly {
                D3D12_DSV_FLAG_READ_ONLY_DEPTH
            } else {
                D3D12_DSV_FLAG_NONE
            },
            ..Default::default()
        };
        if self.desc.SampleDesc.Count > 1 {
            assert_eq!(self.desc.DepthOrArraySize, 1);
            view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DMS;
        } else if self.desc.DepthOrArraySize > 1 {
            view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DARRAY;
            view.Anonymous.Texture2DArray = D3D12_TEX2D_ARRAY_DSV {
                MipSlice: 0,
                FirstArraySlice: layer,
                ArraySize: 1,
            };
        }
        // SAFETY: Depth resources use the R32 type family. The view selects
        // an existing layer or the single multisampled depth attachment.
        unsafe {
            device.CreateDepthStencilView(&self.raw, Some(&view), handle);
        }
    }
    pub fn srv(&self, device: &ID3D12Device, handle: D3D12_CPU_DESCRIPTOR_HANDLE, array: bool) {
        let format = if self.desc.Format == DXGI_FORMAT_R32_TYPELESS {
            DXGI_FORMAT_R32_FLOAT
        } else {
            self.desc.Format
        };
        let levels = u32::from(self.desc.MipLevels);
        let mut view = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            ..Default::default()
        };
        if self.desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D {
            view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE3D;
            view.Anonymous.Texture3D = D3D12_TEX3D_SRV {
                MipLevels: levels,
                ..Default::default()
            };
        } else if self.desc.SampleDesc.Count > 1 {
            view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DMS;
        } else if array {
            view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
            view.Anonymous.Texture2DArray = D3D12_TEX2D_ARRAY_SRV {
                MipLevels: levels,
                ArraySize: self.desc.DepthOrArraySize.into(),
                ..Default::default()
            };
        } else {
            assert_eq!(self.desc.DepthOrArraySize, 1);
            view.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
            view.Anonymous.Texture2D = D3D12_TEX2D_SRV {
                MipLevels: levels,
                ..Default::default()
            };
        }
        // SAFETY: The dimension matches this resource and its packed mip range.
        // An array view remains an array even with a single material layer.
        unsafe {
            device.CreateShaderResourceView(&self.raw, Some(&view), handle);
        }
    }
}

#[cfg(any(feature = "forest", feature = "compat-probe"))]
pub(super) fn upload_buffer(device: &ID3D12Device, data: &[u8]) -> Result<ID3D12Resource> {
    Ok(upload_parts(device, &[data], None)?.0)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MeshUploadCpu {
    pub upload_create_ns: u64,
    pub map_ns: u64,
    pub copy_ns: u64,
    pub unmap_ns: u64,
    pub default_create_ns: u64,
    pub record_ns: u64,
}

fn timed<T>(total: Option<&mut u64>, operation: impl FnOnce() -> T) -> T {
    let start = total.as_ref().map(|_| Instant::now());
    let result = operation();
    if let (Some(total), Some(start)) = (total, start) {
        *total += start.elapsed().as_nanos() as u64;
    }
    result
}

fn upload_size(parts: &[&[u8]]) -> Result<usize> {
    let len = parts
        .iter()
        .try_fold(0usize, |n, data| n.checked_add(data.len()))
        .context("Upload overflow")?;
    ensure!(len > 0, "Empty upload");
    Ok(len)
}

fn upload_parts(
    device: &ID3D12Device,
    parts: &[&[u8]],
    mut cpu: Option<&mut MeshUploadCpu>,
) -> Result<(ID3D12Resource, u64)> {
    let len = upload_size(parts)?;
    let (resource, size) = reserve_upload(device, len, cpu.as_deref_mut())?;
    fill_upload(&resource, parts, 0, size, cpu)?;
    Ok((resource, len as u64))
}

fn reserve_upload(
    device: &ID3D12Device,
    len: usize,
    cpu: Option<&mut MeshUploadCpu>,
) -> Result<(ID3D12Resource, usize)> {
    let size = len
        .checked_next_multiple_of(256)
        .context("Upload padding overflow")?;
    let resource = timed(cpu.map(|c| &mut c.upload_create_ns), || {
        buffer(
            device,
            size as u64,
            D3D12_HEAP_TYPE_UPLOAD,
            D3D12_RESOURCE_STATE_GENERIC_READ,
            D3D12_RESOURCE_FLAG_NONE,
        )
    })?;
    Ok((resource, size))
}

/// A checked range of the scene-owned upload buffer. Its frame slot must
/// already have retired and remain exclusively owned while recording.
#[cfg(feature = "forest")]
pub(crate) struct MeshStaging<'a> {
    resource: &'a ID3D12Resource,
    offset: usize,
    len: usize,
}

pub(super) struct MeshDestination<'a> {
    pub resource: &'a ID3D12Resource,
    pub offset: u64,
}

#[cfg(feature = "stage")]
pub(super) fn write_frame(resource: &ID3D12Resource, parts: &[&[u8]]) -> Result<()> {
    let len = upload_size(parts)?;
    // SAFETY: This slot owns the upload resource for the whole call.
    let desc = unsafe { resource.GetDesc() };
    ensure!(
        desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER && desc.Width >= len as u64,
        "Stage upload exceeds allocated buffer"
    );
    fill_upload(resource, parts, 0, len, None)
}

fn fill_upload(
    resource: &ID3D12Resource,
    parts: &[&[u8]],
    offset: usize,
    committed: usize,
    mut cpu: Option<&mut MeshUploadCpu>,
) -> Result<()> {
    let len = upload_size(parts)?;
    ensure!(len <= committed, "Upload data exceeds reserved range");
    let end = offset
        .checked_add(committed)
        .context("Upload range overflow")?;
    let mut out: *mut c_void = ptr::null_mut();
    timed(cpu.as_deref_mut().map(|c| &mut c.map_ns), || {
        // SAFETY: This is a CPU-visible upload buffer, mapped for writes only.
        unsafe { resource.Map(0, Some(&D3D12_RANGE::default()), Some(&mut out)) }
    })?;
    if out.is_null() {
        // SAFETY: A successful Map needs an Unmap even if it returned null.
        unsafe { resource.Unmap(0, Some(&D3D12_RANGE::default())) };
        anyhow::bail!("Null upload pointer");
    }
    timed(cpu.as_deref_mut().map(|c| &mut c.copy_ns), || {
        // SAFETY: The buffer owns this allocation or a fence-retired span.
        // The checked input length and padding cover exactly committed bytes.
        unsafe {
            let mut dst = out.cast::<u8>().add(offset);
            for data in parts {
                ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
                dst = dst.add(data.len());
            }
            ptr::write_bytes(dst, 0, committed - len);
        }
    });
    timed(cpu.map(|c| &mut c.unmap_ns), || {
        // SAFETY: The range reflects exactly the region written.
        unsafe {
            resource.Unmap(
                0,
                Some(&D3D12_RANGE {
                    Begin: offset,
                    End: end,
                }),
            )
        };
    });
    Ok(())
}

pub(super) fn mesh_buffer(
    device: &ID3D12Device,
    slot: &mut Slot,
    data: &[u8],
) -> Result<ID3D12Resource> {
    mesh_parts(device, slot, &[data])
}

pub(super) fn mesh_parts(
    device: &ID3D12Device,
    slot: &mut Slot,
    parts: &[&[u8]],
) -> Result<ID3D12Resource> {
    let (upload, len) = upload_parts(device, parts, None)?;
    MeshSource { upload, len }.record(device, slot)
}

/// An initialized, single-use upload kept alive through its copy fence.
pub(super) struct MeshSource {
    upload: ID3D12Resource,
    len: u64,
}

impl MeshSource {
    pub(super) fn record(self, device: &ID3D12Device, slot: &mut Slot) -> Result<ID3D12Resource> {
        let result = copy_mesh(device, &slot.list, &self.upload, 0, self.len, None, None)?;
        slot.uploads.push(self.upload);
        Ok(result)
    }
}

#[cfg(feature = "stage")]
pub(super) fn reserve_landscape<'a>(
    device: &ID3D12Device,
    pages: std::slice::Chunks<'a, u8>,
) -> Result<impl FnOnce() -> Result<Vec<MeshSource>> + 'a> {
    // Creating uploads concurrently with the direct queue can serialize
    // inside the driver. Only the map and fill run on the worker.
    let mut pending = Vec::with_capacity(pages.len());
    for page in pages {
        let (upload, size) = reserve_upload(device, page.len(), None)?;
        pending.push((page, upload, size));
    }
    Ok(move || {
        pending
            .into_iter()
            .map(|(page, upload, size)| {
                fill_upload(&upload, &[page], 0, size, None)?;
                Ok(MeshSource {
                    upload,
                    len: page.len() as u64,
                })
            })
            .collect()
    })
}

#[cfg(feature = "forest")]
pub(super) fn mesh_page(
    device: &ID3D12Device,
    slot: &mut Slot,
    bytes: &[u8],
    staging: Option<MeshStaging<'_>>,
    destination: Option<MeshDestination<'_>>,
    mut cpu: Option<&mut MeshUploadCpu>,
) -> Result<ID3D12Resource> {
    if let Some(staging) = staging {
        ensure!(
            staging.len == bytes.len(),
            "Mesh staging range size changed"
        );
        fill_upload(
            staging.resource,
            &[bytes],
            staging.offset,
            staging.len,
            cpu.as_deref_mut(),
        )?;
        // The scene owns the persistent upload range through the slot fence.
        return copy_mesh(
            device,
            &slot.list,
            staging.resource,
            staging.offset as u64,
            bytes.len() as u64,
            destination,
            cpu,
        );
    }
    let (src, len) = upload_parts(device, &[bytes], cpu.as_deref_mut())?;
    let result = copy_mesh(device, &slot.list, &src, 0, len, destination, cpu)?;
    slot.uploads.push(src);
    Ok(result)
}

fn copy_mesh(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    src: &ID3D12Resource,
    source_offset: u64,
    len: u64,
    destination: Option<MeshDestination<'_>>,
    mut cpu: Option<&mut MeshUploadCpu>,
) -> Result<ID3D12Resource> {
    let independent = destination.is_none();
    let (res, destination_offset) = if let Some(span) = destination {
        (span.resource.clone(), span.offset)
    } else {
        let resource = timed(cpu.as_deref_mut().map(|c| &mut c.default_create_ns), || {
            buffer(
                device,
                len,
                D3D12_HEAP_TYPE_DEFAULT,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_FLAG_NONE,
            )
        })?;
        (resource, 0)
    };
    timed(cpu.map(|c| &mut c.record_ns), || {
        // SAFETY: The source is initialized and retained through the fence.
        // Each pooled destination excludes live and retiring spans. Any prior
        // use passed the evicting slot's fence. All copies precede the shared
        // transition in finish_uploads. Independent destinations are new.
        unsafe { list.CopyBufferRegion(&res, destination_offset, src, source_offset, len) };
        if independent {
            transition(
                list,
                &res,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER | D3D12_RESOURCE_STATE_INDEX_BUFFER,
            );
        }
    });
    Ok(res)
}

pub(super) fn address(buffer: &ID3D12Resource) -> u64 {
    // SAFETY: Callers pass allocated buffers retained until their fence completes.
    unsafe { buffer.GetGPUVirtualAddress() }
}

pub(super) fn viewport(list: &ID3D12GraphicsCommandList, [width, height]: [u32; 2]) {
    // SAFETY: The view and scissor arrays are copied during command recording.
    unsafe {
        list.RSSetViewports(&[D3D12_VIEWPORT {
            Width: width as f32,
            Height: height as f32,
            MaxDepth: 1.,
            ..Default::default()
        }]);
        list.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
            right: width as i32,
            bottom: height as i32,
            ..Default::default()
        }]);
        list.IASetPrimitiveTopology(
            windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        );
    }
}

#[cfg(any(feature = "forest", feature = "compat-probe"))]
pub(super) fn model_input() -> [D3D12_INPUT_ELEMENT_DESC; 9] {
    let input = |index, format, offset, instance| D3D12_INPUT_ELEMENT_DESC {
        SemanticName: windows::core::s!("LOC"),
        SemanticIndex: index,
        Format: format,
        InputSlot: u32::from(instance),
        AlignedByteOffset: offset,
        InputSlotClass: if instance {
            D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA
        } else {
            D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA
        },
        InstanceDataStepRate: u32::from(instance),
    };
    [
        input(0, DXGI_FORMAT_R32G32B32_FLOAT, 0, false),
        input(1, DXGI_FORMAT_R8G8B8A8_SNORM, 12, false),
        input(2, DXGI_FORMAT_R8G8B8A8_SNORM, 16, false),
        input(3, DXGI_FORMAT_R32G32_FLOAT, 20, false),
        input(4, DXGI_FORMAT_R16G16B16A16_SNORM, 28, false),
        input(5, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, true),
        input(6, DXGI_FORMAT_R32G32B32A32_FLOAT, 16, true),
        input(7, DXGI_FORMAT_R32G32B32A32_FLOAT, 32, true),
        input(8, DXGI_FORMAT_R32G32B32A32_FLOAT, 48, true),
    ]
}
