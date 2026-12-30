//! Resources for immediate D3D12 command recording.
use crate::{
    queue::Slot,
    resource::{allocate, buffer, transition},
};
use anyhow::{Context, Result, ensure};
use std::{ffi::c_void, ptr};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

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

fn upload_size(parts: &[&[u8]]) -> Result<usize> {
    let len = parts
        .iter()
        .try_fold(0usize, |n, data| n.checked_add(data.len()))
        .context("Upload overflow")?;
    ensure!(len > 0, "Empty upload");
    Ok(len)
}

fn upload_parts(device: &ID3D12Device, parts: &[&[u8]]) -> Result<(ID3D12Resource, u64)> {
    let len = upload_size(parts)?;
    let (resource, size) = reserve_upload(device, len)?;
    fill_upload(&resource, parts, size)?;
    Ok((resource, len as u64))
}

fn reserve_upload(device: &ID3D12Device, len: usize) -> Result<(ID3D12Resource, usize)> {
    let size = len
        .checked_next_multiple_of(256)
        .context("Upload padding overflow")?;
    let resource = buffer(
        device,
        size as u64,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_STATE_GENERIC_READ,
        D3D12_RESOURCE_FLAG_NONE,
    )?;
    Ok((resource, size))
}

pub(super) fn write_frame(resource: &ID3D12Resource, parts: &[&[u8]]) -> Result<()> {
    let len = upload_size(parts)?;
    // SAFETY: This slot owns the upload resource for the whole call.
    let desc = unsafe { resource.GetDesc() };
    ensure!(
        desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER && desc.Width >= len as u64,
        "Stage upload exceeds allocated buffer"
    );
    fill_upload(resource, parts, len)
}

fn fill_upload(resource: &ID3D12Resource, parts: &[&[u8]], committed: usize) -> Result<()> {
    let len = upload_size(parts)?;
    ensure!(len <= committed, "Upload data exceeds reserved range");
    let mut out: *mut c_void = ptr::null_mut();
    // SAFETY: This is a CPU-visible upload buffer, mapped for writes only.
    unsafe { resource.Map(0, Some(&D3D12_RANGE::default()), Some(&mut out)) }?;
    if out.is_null() {
        // SAFETY: A successful Map needs an Unmap even if it returned null.
        unsafe { resource.Unmap(0, Some(&D3D12_RANGE::default())) };
        anyhow::bail!("Null upload pointer");
    }
    // SAFETY: The buffer owns this allocation or a fence-retired span. The
    // checked input length and padding cover exactly the committed bytes,
    // which is also the range reported to Unmap.
    unsafe {
        let mut dst = out.cast::<u8>();
        for data in parts {
            ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
            dst = dst.add(data.len());
        }
        ptr::write_bytes(dst, 0, committed - len);
        resource.Unmap(
            0,
            Some(&D3D12_RANGE {
                Begin: 0,
                End: committed,
            }),
        );
    }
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
    let (upload, len) = upload_parts(device, parts)?;
    MeshSource { upload, len }.record(device, slot)
}

/// An initialized, single-use upload kept alive through its copy fence.
pub(super) struct MeshSource {
    upload: ID3D12Resource,
    len: u64,
}

impl MeshSource {
    pub(super) fn record(self, device: &ID3D12Device, slot: &mut Slot) -> Result<ID3D12Resource> {
        let result = copy_mesh(device, &slot.list, &self.upload, self.len)?;
        slot.uploads.push(self.upload);
        Ok(result)
    }
}

pub(super) fn reserve_landscape<'a>(
    device: &ID3D12Device,
    pages: std::slice::Chunks<'a, u8>,
) -> Result<impl FnOnce() -> Result<Vec<MeshSource>> + 'a> {
    // Creating uploads concurrently with the direct queue can serialize
    // inside the driver. Only the map and fill run on the worker.
    let mut pending = Vec::with_capacity(pages.len());
    for page in pages {
        let (upload, size) = reserve_upload(device, page.len())?;
        pending.push((page, upload, size));
    }
    Ok(move || {
        pending
            .into_iter()
            .map(|(page, upload, size)| {
                fill_upload(&upload, &[page], size)?;
                Ok(MeshSource {
                    upload,
                    len: page.len() as u64,
                })
            })
            .collect()
    })
}

fn copy_mesh(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    src: &ID3D12Resource,
    len: u64,
) -> Result<ID3D12Resource> {
    let res = buffer(
        device,
        len,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_STATE_COMMON,
        D3D12_RESOURCE_FLAG_NONE,
    )?;
    // SAFETY: The source is initialized and retained through the fence. The
    // destination is new.
    unsafe { list.CopyBufferRegion(&res, 0, src, 0, len) };
    transition(
        list,
        &res,
        D3D12_RESOURCE_STATE_COPY_DEST,
        D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER | D3D12_RESOURCE_STATE_INDEX_BUFFER,
    );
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
