use super::{
    objects::*,
    pipeline::{Pass, Pipeline},
};
use crate::{
    platform::Platform,
    queue::{Lifetime, Queue},
    resource::transition,
    transfer,
};
use anyhow::{Context, Result, ensure};
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

const SIZE: [u32; 2] = [1024, 1024];

/// One model group from the existing packed forest ABI. All inputs use
/// little-endian bytes. The instance index is relative to the entire buffer.
pub struct ShadowInput<'a> {
    pub vertices: &'a [u8],
    pub indices: &'a [u8],
    pub instances: &'a [u8],
    pub first_instance: u32,
    pub camera: &'a [u8],
    pub wind: &'a [u8],
    pub colour: &'a [u8],
    pub side: u32,
    pub mips: u32,
    pub anisotropy: u32,
}

pub struct ShadowOutput {
    pub depth: Vec<u8>,
    pub gpu_ns: u64,
    pub warnings: u64,
}

impl ShadowInput<'_> {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.vertices.len().is_multiple_of(36)
                && (36..=64 << 20).contains(&self.vertices.len()),
            "Invalid packed vertex count"
        );
        ensure!(
            self.indices.len().is_multiple_of(12) && (12..=64 << 20).contains(&self.indices.len()),
            "Expected a bounded list of u32 triangles"
        );
        let vertices = self.vertices.len() / 36;
        ensure!(
            self.indices
                .as_chunks::<4>()
                .0
                .iter()
                .all(|v| (u32::from_le_bytes(*v) as usize) < vertices),
            "Triangle references a missing vertex"
        );
        ensure!(
            self.instances.len().is_multiple_of(64)
                && self.instances.len() <= 4 << 20
                && (self.first_instance as usize) < self.instances.len() / 64,
            "Invalid instance index"
        );
        ensure!(
            self.camera.len() == 432 && self.wind.len() == 32 * 8 * 32 * 4,
            "Check camera layout and wind volume"
        );
        ensure!(
            matches!((self.side, self.mips), (2048, 10) | (1024, 9)),
            "Expected the Full or Lean branch mip chain"
        );
        let bytes = (0..self.mips)
            .map(|i| (self.side >> i).pow(2) as usize)
            .sum::<usize>();
        ensure!(self.colour.len() == bytes, "Invalid BC3 material length");
        ensure!(
            matches!(self.anisotropy, 2 | 8),
            "Expected tile anisotropy 2 or 8"
        );
        Ok(())
    }
}

pub(crate) fn draw_shadow(platform: &Platform, input: &ShadowInput<'_>) -> Result<ShadowOutput> {
    input.validate()?;
    let d = &platform.device;
    let mut queue = Queue::new(d)?;
    let slot = queue.start()?;
    let program = Pipeline::new(d, Pass::Shadow, DXGI_FORMAT_UNKNOWN, input.anisotropy)?;
    let vertices = mesh_buffer(d, slot, input.vertices)?;
    let indices = mesh_buffer(d, slot, input.indices)?;
    let instances = upload_buffer(d, input.instances)?;
    let camera = upload_buffer(d, input.camera)?;
    let mut flags = [0u8; 16];
    flags[..4].copy_from_slice(&1f32.to_le_bytes());
    let material = upload_buffer(d, &flags)?;
    let mut colour_desc = Texture::image(DXGI_FORMAT_BC3_UNORM_SRGB, [input.side, input.side]);
    colour_desc.MipLevels = input.mips as u16;
    let colour = Texture::sampled(d, slot, colour_desc, input.colour)?;
    let mut volume = Texture::image(DXGI_FORMAT_R8G8B8A8_SNORM, [32, 8]);
    volume.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    volume.DepthOrArraySize = 32;
    let wind = Texture::sampled(d, slot, volume, input.wind)?;
    let depth = Texture::depth(d, SIZE, 1, 1)?;
    let views = Heap::new(d, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 2)?;
    let dsv = Heap::new(d, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 1)?;
    wind.srv(d, views.cpu(0), false);
    colour.srv(d, views.cpu(1), true);
    depth.dsv(d, dsv.cpu(0), 0, false);
    let list = &slot.list;
    let vb = [
        D3D12_VERTEX_BUFFER_VIEW {
            BufferLocation: address(&vertices),
            SizeInBytes: input.vertices.len() as u32,
            StrideInBytes: 36,
        },
        D3D12_VERTEX_BUFFER_VIEW {
            BufferLocation: address(&instances),
            SizeInBytes: input.instances.len() as u32,
            StrideInBytes: 64,
        },
    ];
    let ib = D3D12_INDEX_BUFFER_VIEW {
        BufferLocation: address(&indices),
        SizeInBytes: input.indices.len() as u32,
        Format: DXGI_FORMAT_R32_UINT,
    };
    let root = &program.bindings;
    let handle = dsv.cpu(0);
    slot.stamps.mark(list);
    viewport(list, SIZE);
    // SAFETY: The validated index range and first instance fit the two bound
    // streams. Both CBVs start at aligned buffer addresses. Slots t25 and
    // t0 space1 follow the depth program's layout. All owners enter Lifetime
    // before executing this list, including both descriptor heaps.
    unsafe {
        list.SetPipelineState(&program.state);
        list.SetGraphicsRootSignature(&program.root);
        list.SetGraphicsRootConstantBufferView(
            root.camera.context("Missing camera")?,
            address(&camera),
        );
        list.SetGraphicsRootConstantBufferView(
            root.material.context("Missing cutout flags")?,
            address(&material),
        );
        list.SetDescriptorHeaps(&[Some(views.raw.clone())]);
        list.SetGraphicsRootDescriptorTable(root.srv_table, views.gpu(0));
        list.OMSetRenderTargets(0, None, false, Some(&handle));
        list.ClearDepthStencilView(handle, D3D12_CLEAR_FLAG_DEPTH, 1., 0, &[]);
        list.IASetVertexBuffers(0, Some(&vb));
        list.IASetIndexBuffer(Some(&ib));
        list.DrawIndexedInstanced(
            (input.indices.len() / 4) as u32,
            1,
            0,
            0,
            input.first_instance,
        );
    }
    slot.stamps.mark(list);
    transition(
        list,
        &depth.raw,
        D3D12_RESOURCE_STATE_DEPTH_WRITE,
        D3D12_RESOURCE_STATE_COPY_SOURCE,
    );
    let readback = transfer::readback(d, list, &depth.raw, 0, 1)?;
    let keep = (
        program, vertices, indices, instances, camera, material, colour, wind, depth, views, dsv,
    );
    let mut work = Lifetime {
        platform: platform.clone(),
        queue: ManuallyDrop::new(queue),
        resources: ManuallyDrop::new((readback, keep)),
    };
    work.queue.submit()?;
    let (_, timings) = work
        .queue
        .retire(platform, 0)?
        .context("Missing shadow fence")?;
    let warnings = platform.check_messages()?;
    // SAFETY: This is the only submission to the new queue. Its fence covers
    // both the depth copy and timestamp resolve for slot zero.
    let depth = unsafe { work.resources.0.packed()? };
    let gpu_ns = *timings.first().context("Missing shadow GPU timing")?;
    Ok(ShadowOutput {
        depth,
        gpu_ns,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_invalid_buffers_before_recording_commands() {
        let mip_bytes = (0..9).map(|i| (1024usize >> i).pow(2)).sum();
        let texels = vec![0; mip_bytes];
        let source = ShadowInput {
            vertices: &[0; 36 * 3],
            indices: &[0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0],
            instances: &[0; 128],
            first_instance: 1,
            camera: &[0; 432],
            wind: &[0; 32768],
            colour: &texels,
            side: 1024,
            mips: 9,
            anisotropy: 2,
        };
        source.validate().unwrap();
        assert!(
            ShadowInput {
                vertices: &[0; 72],
                ..source
            }
            .validate()
            .is_err()
        );
        assert!(
            ShadowInput {
                indices: &source.indices[..11],
                ..source
            }
            .validate()
            .is_err()
        );
        assert!(
            ShadowInput {
                first_instance: 2,
                ..source
            }
            .validate()
            .is_err()
        );
        assert!(
            ShadowInput {
                colour: &texels[..mip_bytes - 1],
                ..source
            }
            .validate()
            .is_err()
        );
        assert!(
            ShadowInput {
                wind: &source.wind[..32767],
                ..source
            }
            .validate()
            .is_err()
        );
        assert!(
            ShadowInput {
                mips: u32::MAX,
                ..source
            }
            .validate()
            .is_err()
        );
    }
}
