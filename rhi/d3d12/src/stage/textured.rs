//! Resident sRGB images and textured draws over the normal frame upload.
use super::{
    Frame, Heap, Layers, Output, PHOTO, Resources, STRIDE, ScopedStage, Shading, Targets, Texture,
    lamp, pipeline, retire, transfer, transition,
};
use crate::{Presentation, queue::Slot, surface::OUTPUT};
use anyhow::{Context, Result, ensure};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::DXGI_FORMAT};

/// Row-major RGBA8, top row first. Opaque surfaces ignore alpha.
pub struct BaseColor<'a> {
    pub size: [u32; 2],
    pub rgba: &'a [u8],
}

/// Position, normal, UV and two zeros as 10 little-endian floats per vertex.
/// The stage interpolates UVs, samples a repeating sRGB image and multiplies
/// by the linear material factor. Front faces are counterclockwise.
pub struct Textured<'a> {
    pub image: usize,
    pub factor: [f32; 3],
    pub double_sided: bool,
    pub vertices: &'a [u8],
}

pub(super) struct Images {
    textures: Vec<Texture>,
    heap: Heap,
    root: ID3D12RootSignature,
    state: ID3D12PipelineState,
}

pub(super) fn validate(colors: &[BaseColor<'_>]) -> Result<()> {
    ensure!(
        (1..=128).contains(&colors.len()),
        "Expected 1 to 128 base colours"
    );
    let mut remaining = 128usize << 20;
    for image in colors {
        let [w, h] = image.size;
        ensure!(
            (1..=4096).contains(&w)
                && (1..=4096).contains(&h)
                && (w * h * 4) as usize == image.rgba.len(),
            "Invalid base colour size"
        );
        remaining = remaining
            .checked_sub(image.rgba.len())
            .context("Base colours exceed 128 MiB")?;
    }
    Ok(())
}

impl ScopedStage<'_> {
    /// Install all actor images once on a linear stage. Draws refer to this order.
    pub fn with_base_colors(mut self, colors: &[BaseColor<'_>]) -> Result<Self> {
        validate(colors)?;
        let inner = &mut self.0;
        let r = &mut *inner.resources;
        ensure!(
            r.usable && r.images.is_none() && r.shading == Shading::Linear,
            "Expected a linear stage without base colours"
        );
        let i = inner.queue.index();
        retire(
            &mut inner.queue,
            &inner.platform,
            i,
            &mut r.timings,
            r.targets.sampling,
            r.posed[i],
        )?;
        let format = if matches!(r.output, Output::Display(_)) {
            OUTPUT
        } else {
            PHOTO
        };
        r.images = Some(Images::new(
            &inner.platform.device,
            inner.queue.start()?,
            &r.targets,
            format,
            colors,
        )?);
        r.posed[i] = false;
        inner.queue.submit()?;
        Ok(self)
    }

    /// Present textured actors alongside the regular world, actors and overlay.
    pub fn present_textured(
        &mut self,
        frame: &Frame<'_>,
        draws: &[Textured<'_>],
    ) -> Result<Presentation> {
        ensure!(
            matches!(self.0.resources.output, Output::Display(_)),
            "Expected a window stage"
        );
        self.render(frame, Layers::default(), false, None, draws)
    }

    pub fn capture_textured(
        &mut self,
        frame: &Frame<'_>,
        draws: &[Textured<'_>],
    ) -> Result<Vec<u8>> {
        self.read_frame(frame, Layers::default(), None, draws)
    }
}

impl Images {
    fn new(
        device: &ID3D12Device,
        slot: &mut Slot,
        targets: &Targets,
        format: DXGI_FORMAT,
        colors: &[BaseColor<'_>],
    ) -> Result<Self> {
        let (root, state) = pipeline::textured(device, format, targets.sampling)?;
        let heap = Heap::new(
            device,
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            3 + colors.len() as u32,
        )?;
        targets.sun.srv(device, heap.cpu(0), false);
        lamp::bind(device, heap.cpu(1), None);
        lamp::bind(device, heap.cpu(2), targets.lamp.as_ref());
        let mut textures = Vec::with_capacity(colors.len());
        for (index, c) in colors.iter().enumerate() {
            let texture = Texture::new(
                device,
                Texture::image(PHOTO, c.size),
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
            )?;
            slot.uploads.push(transfer::upload(
                device,
                &slot.list,
                &texture.raw,
                0,
                1,
                c.rgba,
            )?);
            transition(
                &slot.list,
                &texture.raw,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            );
            texture.srv(device, heap.cpu(3 + index as u32), false);
            textures.push(texture);
        }
        Ok(Self {
            textures,
            heap,
            root,
            state,
        })
    }
}

impl Resources<'_> {
    pub(super) fn check_draws(&self, draws: &[Textured<'_>]) -> Result<()> {
        if draws.is_empty() {
            return Ok(());
        }
        let count = self
            .images
            .as_ref()
            .context("No stage base colours")?
            .textures
            .len();
        ensure!(draws.len() <= 4096, "Too many textured draws");
        let mut remaining = 32usize << 20;
        for draw in draws {
            ensure!(
                draw.image < count && draw.factor.iter().all(|v| (0.0..=1.).contains(v)),
                "Invalid base colour reference or factor"
            );
            let bytes = draw.vertices;
            remaining = remaining
                .checked_sub(bytes.len())
                .context("Textured actors exceed 32 MiB")?;
            ensure!(
                !bytes.is_empty() && bytes.len().is_multiple_of(3 * STRIDE as usize),
                "Expected textured triangles"
            );
            for vertex in bytes.as_chunks::<40>().0 {
                ensure!(
                    vertex[32..] == [0; 8]
                        && vertex[..32]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|b| f32::from_le_bytes(*b).is_finite()),
                    "Invalid textured vertex"
                );
            }
        }
        Ok(())
    }

    pub(super) fn draw_textured(
        &self,
        list: &ID3D12GraphicsCommandList,
        bindings: &super::Bindings,
        ordinary: u32,
        local: bool,
        draws: &[Textured<'_>],
    ) {
        let images = self.images.as_ref().expect("Validated textured draws");
        let actors = bindings.actors.as_ref().expect("Nonempty textured upload");
        // SAFETY: Both heaps and all their textures live on this stage. The slot
        // retains one contiguous actor buffer, checked before recording. Each draw
        // consumes its own complete triangle interval after the ordinary actors.
        unsafe {
            list.SetGraphicsRootSignature(&images.root);
            list.SetPipelineState(&images.state);
            list.SetDescriptorHeaps(&[Some(images.heap.raw.clone())]);
            list.SetGraphicsRootConstantBufferView(0, bindings.globals);
            list.SetGraphicsRootDescriptorTable(1, images.heap.gpu(0));
            list.SetGraphicsRootDescriptorTable(2, images.heap.gpu(if local { 2 } else { 1 }));
            list.IASetVertexBuffers(0, Some(std::slice::from_ref(actors)));
            let mut first = ordinary / STRIDE;
            for draw in draws {
                let [r, g, b] = draw.factor;
                let values = [r, g, b, if draw.double_sided { 1. } else { 0. }];
                list.SetGraphicsRootDescriptorTable(4, images.heap.gpu(3 + draw.image as u32));
                list.SetGraphicsRoot32BitConstants(5, 4, values.as_ptr().cast(), 0);
                let count = draw.vertices.len() as u32 / STRIDE;
                list.DrawInstanced(count, 1, first, 0);
                first += count;
            }
            // A heap or signature switch invalidates descriptor tables. The HUD
            // needs the original CBV and the MSAA resolve binds its own SRV.
            list.SetGraphicsRootSignature(&self.pipeline.root);
            list.SetDescriptorHeaps(&[Some(self.targets.srv.raw.clone())]);
            list.SetGraphicsRootConstantBufferView(0, bindings.globals);
        }
    }
}
