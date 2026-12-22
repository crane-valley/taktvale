//! Native stage for a resident world, moving actors and a pixel-space overlay.
//! All geometry is unindexed. Each vertex has 10 little-endian f32 values:
//! position, normal, linear RGB and material (opacity for overlays).
use crate::{
    IN_FLIGHT, Options, Presentation,
    objects::{self, Heap, Texture},
    platform::Platform,
    queue::{Lifetime, Queue, Slot},
    resource::transition,
    surface::{OUTPUT, Surface},
    transfer::{self, Readback},
};
use anyhow::{Context, Result, ensure};
use raw_window_handle::HasWindowHandle;
use serde_json::Value;
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

mod lamp;
mod pipeline;
mod sampling;
use sampling::Multisample;
pub use sampling::Sampling;
#[cfg(test)]
mod tests;
mod upload;

use lamp::Lamp;
use pipeline::Pipeline;
use upload::{Bindings, Upload};

include!(concat!(env!("OUT_DIR"), "/stage_dxil.rs"));

const PHOTO: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
const STRIDE: u32 = 40;

/// Projection rows map local positions into D3D clip space. The orthographic
/// shadow projection omits its constant w row. Colours are linear RGB.
#[derive(Clone, Copy, Debug)]
pub struct Lighting {
    pub clip: [[f32; 4]; 4],
    pub shadow: [[f32; 4]; 3],
    pub eye: [f32; 3],
    pub seconds: f32,
    pub toward_sun: [f32; 3],
    pub normal_bias: f32,
    pub sunlight: [f32; 3],
    pub depth_bias: f32,
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub mist: [f32; 3],
    pub fog_density: f32,
    pub lamp: [f32; 3],
    pub lamp_radius: f32,
    pub emission: [f32; 3],
}

impl Lighting {
    fn pack(&self, [w, h]: [u32; 2], shadow: u32, lamp_side: u32) -> Result<[u8; 256]> {
        let vector = |[x, y, z]: [f32; 3], v| [x, y, z, v];
        let sun_length = self.toward_sun.iter().map(|v| v * v).sum::<f32>();
        ensure!(
            (sun_length - 1.).abs() < 0.01,
            "Stage sun must be a unit direction"
        );
        ensure!(
            self.fog_density >= 0. && self.normal_bias >= 0. && self.depth_bias >= 0.,
            "Invalid stage fog or shadow bias"
        );
        let attenuation = if self.emission == [0.; 3] {
            0.
        } else {
            ensure!(
                self.lamp_radius.is_finite() && self.lamp_radius > 0.,
                "Invalid active lamp radius"
            );
            let falloff = self.lamp_radius.recip().powi(2);
            ensure!(
                falloff.is_normal(),
                "Lamp falloff is outside the supported range"
            );
            falloff
        };
        let lamp_width = if lamp_side == 0 || attenuation == 0. {
            0.
        } else {
            1. / lamp_side as f32
        };
        let rows = [
            self.clip[0],
            self.clip[1],
            self.clip[2],
            self.clip[3],
            self.shadow[0],
            self.shadow[1],
            self.shadow[2],
            vector(self.eye, self.seconds),
            vector(self.toward_sun, self.normal_bias),
            vector(self.sunlight, self.depth_bias),
            vector(self.sky, 0.),
            vector(self.ground, 0.),
            vector(self.mist, self.fog_density),
            vector(self.lamp, attenuation),
            vector(self.emission, lamp_width),
            [
                w as f32,
                h as f32,
                shadow as f32,
                if lamp_width > 0. {
                    self.lamp_radius
                } else {
                    0.
                },
            ],
        ];
        let mut bytes = [0; 256];
        for (value, dst) in rows.into_iter().flatten().zip(bytes.as_chunks_mut::<4>().0) {
            ensure!(value.is_finite(), "Non-finite stage uniform");
            dst.copy_from_slice(&value.to_le_bytes());
        }
        Ok(bytes)
    }
}

pub struct Frame<'a> {
    pub light: Lighting,
    pub actors: &'a [u8],
    pub overlay: &'a [u8],
}

pub struct World<'a> {
    pub vertices: &'a [u8],
    pub shadow: u32,
    /// Cube face width for the local light. Zero omits the map and its pipeline.
    pub lamp_shadow: u32,
    pub background: [f32; 3],
}

/// Nanoseconds between GPU timestamps. These exclude vertex uploads, readback
/// and presentation. A displayed frame retires asynchronously on slot reuse.
#[derive(Clone, Copy, Debug)]
pub struct Timings {
    pub submission: u64,
    pub shadow_ns: u64,
    pub lamp_ns: u64,
    pub scene_ns: u64,
    pub overlay_ns: u64,
    pub resolve_ns: u64,
}

struct Photo {
    colour: Texture,
    rtv: Heap,
    pending: Option<Readback>,
}

impl Photo {
    fn new(device: &ID3D12Device, size: [u32; 2], [r, g, b]: [f32; 3]) -> Result<Self> {
        ensure!(
            size.into_iter().all(|v| (1..=4096).contains(&v)),
            "Invalid stage capture size"
        );
        let mut target = Texture::image(PHOTO, size);
        target.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        let colour = Texture::new(
            device,
            target,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            Some(&D3D12_CLEAR_VALUE {
                Format: PHOTO,
                Anonymous: D3D12_CLEAR_VALUE_0 {
                    Color: [r, g, b, 1.],
                },
            }),
        )?;
        let rtv = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1)?;
        // SAFETY: A single sRGB render target uses its native typed view.
        unsafe { device.CreateRenderTargetView(&colour.raw, None, rtv.cpu(0)) };
        Ok(Self {
            colour,
            rtv,
            pending: None,
        })
    }
}

enum Output {
    Display(Surface),
    Capture(Photo),
}

struct Targets {
    depth: Texture,
    sampling: Sampling,
    msaa: Option<Multisample>,
    sun: Texture,
    lamp: Option<Lamp>,
    dsv: Heap,
    srv: Heap,
    side: u32,
}

impl Targets {
    fn new(
        device: &ID3D12Device,
        size: [u32; 2],
        side: u32,
        lamp_side: u32,
        sampling: Sampling,
        background: [f32; 3],
    ) -> Result<Self> {
        let depth = Texture::depth(device, size, 1, sampling.count())?;
        let msaa = Multisample::new(device, size, sampling, background)?;
        let sun = Texture::depth(device, [side; 2], 1, 1)?;
        let lamp = (lamp_side > 0)
            .then(|| Lamp::new(device, lamp_side))
            .transpose()?;
        let dsv = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 2)?;
        let srv = Heap::new(
            device,
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            3 + u32::from(msaa.is_some()),
        )?;
        if let Some(target) = &msaa {
            target.colour.srv(device, srv.cpu(3), false);
        }
        depth.dsv(device, dsv.cpu(0), 0, false);
        sun.dsv(device, dsv.cpu(1), 0, false);
        sun.srv(device, srv.cpu(0), false);
        lamp::bind(device, srv.cpu(1), None);
        lamp::bind(device, srv.cpu(2), lamp.as_ref());
        Ok(Self {
            depth,
            msaa,
            sampling,
            sun,
            lamp,
            dsv,
            srv,
            side,
        })
    }
}

struct Resources {
    pipeline: Pipeline,
    targets: Targets,
    output: Output,
    world: Option<(ID3D12Resource, D3D12_VERTEX_BUFFER_VIEW)>,
    uploads: [Upload; IN_FLIGHT],
    size: [u32; 2],
    background: [f32; 3],
    timings: Option<Timings>,
    usable: bool,
}

pub struct Stage(Lifetime<Resources>);

impl Stage {
    pub fn window(
        window: impl HasWindowHandle + 'static,
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
    ) -> Result<Self> {
        Self::window_sampled(window, size, scene, options, Sampling::Single)
    }

    pub fn window_sampled(
        window: impl HasWindowHandle + 'static,
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
        sampling: Sampling,
    ) -> Result<Self> {
        Self::open(Some(Box::new(window)), size, scene, options, sampling)
    }

    pub fn offscreen(size: [u32; 2], scene: World<'_>, options: Options) -> Result<Self> {
        Self::offscreen_sampled(size, scene, options, Sampling::Single)
    }

    pub fn offscreen_sampled(
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
        sampling: Sampling,
    ) -> Result<Self> {
        Self::open(None, size, scene, options, sampling)
    }

    fn open(
        window: Option<Box<dyn HasWindowHandle>>,
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
        sampling: Sampling,
    ) -> Result<Self> {
        let World {
            vertices: world,
            shadow,
            lamp_shadow,
            background,
        } = scene;
        ensure!(
            background.iter().all(|v| (0.0..=1.).contains(v)),
            "Invalid stage background"
        );
        ensure!(
            matches!(shadow, 512 | 1024 | 2048),
            "Expected a 512, 1024 or 2048 shadow map"
        );
        ensure!(
            world.len() <= 128 << 20 && world.len().is_multiple_of(3 * STRIDE as usize),
            "Expected up to 128 MiB of world triangles"
        );
        ensure!(
            matches!(lamp_shadow, 0 | 128 | 256 | 512),
            "Expected 0, 128, 256 or 512 for the lamp shadow"
        );
        let platform = Platform::open(options)?;
        let device = &platform.device;
        sampling.check(device)?;
        let queue = Queue::new(device)?;
        let (output, format) = if let Some(window) = window {
            (
                Output::Display(Surface::new(&platform, &queue, window, size)?),
                OUTPUT,
            )
        } else {
            (
                Output::Capture(Photo::new(device, size, background)?),
                PHOTO,
            )
        };
        let resources = Resources {
            pipeline: Pipeline::new(device, format, sampling, lamp_shadow != 0)?,
            targets: Targets::new(device, size, shadow, lamp_shadow, sampling, background)?,
            output,
            background,
            world: None,
            uploads: std::array::from_fn(|_| Upload::default()),
            size,
            timings: None,
            usable: true,
        };
        let mut stage = Self(Lifetime {
            platform,
            queue: ManuallyDrop::new(queue),
            resources: ManuallyDrop::new(resources),
        });
        if !world.is_empty() {
            let inner = &mut stage.0;
            let buffer = objects::mesh_buffer(&inner.platform.device, inner.queue.start()?, world)?;
            let view = D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: objects::address(&buffer),
                SizeInBytes: world.len() as u32,
                StrideInBytes: STRIDE,
            };
            inner.resources.world = Some((buffer, view));
            inner.queue.submit()?;
        }
        Ok(stage)
    }

    pub fn info(&self) -> Result<Value> {
        let mut info = self.0.platform.describe()?;
        info["stage_samples"] = self.0.resources.targets.sampling.count().into();
        info["lamp_shadow_size"] = self
            .0
            .resources
            .targets
            .lamp
            .as_ref()
            .map_or(0, |l| l.side)
            .into();
        if let Some(map) = &self.0.resources.targets.lamp {
            info["lamp_rebuilds"] = map.updates.get().into();
            info["lamp_reuses"] = map.copies.get().into();
        }
        Ok(info)
    }
    pub fn timings(&self) -> Option<Timings> {
        self.0.resources.timings
    }

    pub fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        let Lifetime {
            platform,
            queue,
            resources: r,
        } = &mut self.0;
        ensure!(r.usable, "Stage session interrupted");
        let r = &mut **r;
        let Output::Display(display) = &mut r.output else {
            anyhow::bail!("Stage capture size is fixed")
        };
        // Allocate first. If DXGI rejects a resize the old depth view remains valid.
        let replacement = if !size.contains(&0) && size != r.size {
            ensure!(
                size.into_iter().all(|v| v <= 8192),
                "Stage window exceeds 8192 pixels per axis"
            );
            let sampling = r.targets.sampling;
            let new_depth = Texture::depth(&platform.device, size, 1, sampling.count())?;
            let new_msaa = Multisample::new(&platform.device, size, sampling, r.background)?;
            Some((new_depth, new_msaa))
        } else {
            None
        };
        display.resize(platform, queue, size)?;
        if let Some((depth, msaa)) = replacement {
            // Surface::resize idled the shared queue before replacing the back buffers.
            depth.dsv(&platform.device, r.targets.dsv.cpu(0), 0, false);
            if let Some(target) = &msaa {
                target
                    .colour
                    .srv(&platform.device, r.targets.srv.cpu(3), false);
            }
            r.targets.msaa = msaa;
            r.targets.depth = depth;
            r.size = size;
        }
        Ok(())
    }

    pub fn present(&mut self, frame: &Frame<'_>) -> Result<Presentation> {
        ensure!(
            matches!(self.0.resources.output, Output::Display(_)),
            "Expected a window stage"
        );
        self.render(frame, false)
    }

    /// Render a synchronous offscreen sample without copying colour back to the CPU.
    pub fn measure(&mut self, frame: &Frame<'_>) -> Result<Timings> {
        ensure!(
            matches!(self.0.resources.output, Output::Capture(_)),
            "Expected an offscreen stage"
        );
        self.render(frame, false)?;
        self.timings().context("Missing stage sample timings")
    }

    /// Returns tightly packed RGBA8 sRGB pixels in top-to-bottom order.
    pub fn capture(&mut self, frame: &Frame<'_>) -> Result<Vec<u8>> {
        ensure!(
            matches!(self.0.resources.output, Output::Capture(_)),
            "Expected an offscreen stage"
        );
        self.render(frame, true)?;
        let Output::Capture(photo) = &mut self.0.resources.output else {
            unreachable!()
        };
        let read = photo.pending.take().context("Missing stage readback")?;
        // SAFETY: render retired this submission and its entire texture copy.
        unsafe { read.packed() }
    }

    fn render(&mut self, frame: &Frame<'_>, readback: bool) -> Result<Presentation> {
        let Lifetime {
            platform,
            queue,
            resources: r,
        } = &mut self.0;
        let r = &mut **r;
        ensure!(r.usable, "Stage session interrupted");
        let (resource, rtv, window) = match &r.output {
            Output::Display(display) => {
                let Some(buffer) = display.current()? else {
                    return Ok(Presentation::Suspended);
                };
                (&buffer.resource, buffer.rtv, true)
            }
            Output::Capture(photo) => (&photo.colour.raw, photo.rtv.cpu(0), false),
        };
        let lamp_side = r.targets.lamp.as_ref().map_or(0, |l| l.side);
        let globals = frame.light.pack(r.size, r.targets.side, lamp_side)?;
        let i = queue.index();
        retire(queue, platform, i, &mut r.timings, r.targets.sampling)?;
        let bindings =
            r.uploads[i].write(&platform.device, &globals, frame.actors, frame.overlay)?;
        // A failed submit or signal can leave a live command list without a
        // fence value. Do not touch that slot or its mapped storage again.
        r.usable = false;
        let slot = queue.start()?;
        if window {
            transition(
                &slot.list,
                resource,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
        }
        r.draw(slot, &bindings, rtv, &frame.light);
        if window {
            transition(
                &slot.list,
                resource,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_PRESENT,
            );
        }
        let result = match &mut r.output {
            Output::Display(display) => queue.execute(|| display.present())?,
            Output::Capture(photo) => {
                if readback {
                    let colour = &photo.colour.raw;
                    transition(
                        &slot.list,
                        colour,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                    );
                    photo.pending = Some(transfer::readback(
                        &platform.device,
                        &slot.list,
                        colour,
                        0,
                        1,
                    )?);
                    transition(
                        &slot.list,
                        colour,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                    );
                }
                let expected = queue.submit()?;
                retire(queue, platform, i, &mut r.timings, r.targets.sampling)?;
                ensure!(
                    r.timings.is_some_and(|t| t.submission == expected),
                    "Stage submission did not retire"
                );
                Presentation::Submitted
            }
        };
        r.usable = true;
        Ok(result)
    }

    pub fn finish(&mut self) -> Result<u64> {
        let Lifetime {
            platform,
            queue,
            resources,
        } = &mut self.0;
        queue.idle(platform)?;
        let sampling = resources.targets.sampling;
        for i in 0..IN_FLIGHT {
            retire(queue, platform, i, &mut resources.timings, sampling)?;
        }
        platform.check_messages()
    }
}

fn retire(
    queue: &mut Queue,
    platform: &Platform,
    index: usize,
    timings: &mut Option<Timings>,
    sampling: Sampling,
) -> Result<()> {
    if let Some((submission, values)) = queue.retire(platform, index)?
        && !values.is_empty()
        && timings.is_none_or(|t| t.submission < submission)
    {
        let (resolve_ns, passes) = if sampling == Sampling::Four {
            let (&resolve, passes) = values.split_last().context("Missing resolve timestamp")?;
            (resolve, passes)
        } else {
            (0, &values[..])
        };
        let (shadow_ns, lamp_ns, scene_ns, overlay_ns) = match *passes {
            [shadow, scene, hud] => (shadow, 0, scene, hud),
            [shadow, lamp, scene, hud] => (shadow, lamp, scene, hud),
            _ => anyhow::bail!("Incomplete stage timestamps"),
        };
        *timings = Some(Timings {
            submission,
            shadow_ns,
            lamp_ns,
            scene_ns,
            overlay_ns,
            resolve_ns,
        });
    }
    Ok(())
}

fn draw(list: &ID3D12GraphicsCommandList, view: &D3D12_VERTEX_BUFFER_VIEW) {
    // SAFETY: Only validated triangle lists are bound. Each slot retains the
    // underlying resource and the draw stays within the exact vertex view.
    unsafe {
        list.IASetVertexBuffers(0, Some(std::slice::from_ref(view)));
        list.DrawInstanced(view.SizeInBytes / STRIDE, 1, 0, 0);
    }
}

impl Resources {
    fn draw(
        &self,
        slot: &mut Slot,
        bindings: &Bindings,
        rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
        light: &Lighting,
    ) {
        let [r, g, b] = self.background;
        let list = &slot.list;
        let targets = &self.targets;
        let pipeline = &self.pipeline;
        let destination = rtv;
        let rtv = targets.msaa.as_ref().map_or(destination, |m| m.rtv.cpu(0));
        let world = || {
            if let Some((_, view)) = &self.world {
                draw(list, view);
            }
            if let Some(view) = &bindings.actors {
                draw(list, view);
            }
        };
        let depth = targets.dsv.cpu(0);
        let shadow = targets.dsv.cpu(1);
        slot.stamps.mark(list);
        objects::viewport(list, [targets.side; 2]);
        // SAFETY: The slot owns the aligned frame CBV. The depth-only PSO
        // has no pixel shader and never references the shadow SRV.
        unsafe {
            list.SetGraphicsRootSignature(&pipeline.root);
            list.SetGraphicsRootConstantBufferView(0, bindings.globals);
            list.SetPipelineState(&pipeline.depth);
            list.OMSetRenderTargets(0, None, false, Some(&shadow));
            list.ClearDepthStencilView(shadow, D3D12_CLEAR_FLAG_DEPTH, 1., 0, &[]);
        }
        world();
        transition(
            list,
            &targets.sun.raw,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        );
        slot.stamps.mark(list);
        let local = targets.lamp.as_ref().filter(|_| light.emission != [0.; 3]);
        if let Some(map) = local {
            map.render(
                list,
                pipeline.lamp.as_ref().expect("Lamp pipeline"),
                light,
                self.world.as_ref().map(|(_, v)| v),
                bindings.actors.as_ref(),
            );
            slot.stamps.mark(list);
        }
        objects::viewport(list, self.size);
        // SAFETY: The tables map t0 to the sun and t1 to the rendered cube
        // or a null view. Both output views match the viewport and scene PSO.
        unsafe {
            list.SetDescriptorHeaps(&[Some(targets.srv.raw.clone())]);
            list.SetGraphicsRootDescriptorTable(1, targets.srv.gpu(0));
            list.SetGraphicsRootDescriptorTable(
                2,
                targets.srv.gpu(if local.is_some() { 2 } else { 1 }),
            );
            list.SetPipelineState(&pipeline.scene);
            list.OMSetRenderTargets(1, Some(&rtv), false, Some(&depth));
            list.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH, 1., 0, &[]);
            list.ClearRenderTargetView(rtv, &[r, g, b, 1.], None);
        }
        world();
        if let Some(map) = local {
            map.finish(list);
        }
        slot.stamps.mark(list);
        if let Some(view) = &bindings.hud {
            // SAFETY: The overlay pixel shader uses no textures and its PSO
            // disables both depth testing and writes to destination alpha.
            unsafe {
                list.SetPipelineState(&pipeline.overlay);
                list.OMSetRenderTargets(1, Some(&rtv), false, None);
            }
            draw(list, view);
        }
        transition(
            list,
            &targets.sun.raw,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
        );
        slot.stamps.mark(list);
        if let Some(msaa) = &targets.msaa {
            msaa.resolve(
                list,
                targets.srv.gpu(3),
                pipeline.resolve.as_ref().expect("Stage resolve pipeline"),
                destination,
            );
            slot.stamps.mark(list);
        }
    }
}
