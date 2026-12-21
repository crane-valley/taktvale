//! Fir Creek uses the client device, surface, wind volume, effect kernel and capture path.
#[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
pub(crate) mod direct;
#[cfg(not(fir_creek_standalone))]
mod indirect;
mod maps;
#[cfg(not(fir_creek_standalone))]
mod pipeline;
mod stream;
mod views;
#[cfg(not(fir_creek_standalone))]
use super::{
    DEPTH, Gpu, attachment,
    timing::{Probe, stamp},
};
use super::{Frame, timing::Omit};
use crate::{
    creek::Site,
    lighting,
    math::{Lens, V},
};
#[cfg(not(fir_creek_standalone))]
use crate::{particles::gpu::Particles, post::HDR, wind::gpu::Air};
use anyhow::{Context, Result, ensure};
#[cfg(not(fir_creek_standalone))]
use maps::Surfaces;
#[cfg(not(fir_creek_standalone))]
use pipeline::Programs;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use views::Views;
#[cfg(not(fir_creek_standalone))]
use views::{Atlas, View};
#[cfg(not(fir_creek_standalone))]
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

#[path = "woodland_shader_sources.rs"]
mod shader_sources;
pub(crate) use shader_sources::SOURCE;

#[cfg(not(fir_creek_standalone))]
fn buffer(binding: u32, value: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: value.as_entire_binding(),
    }
}
#[cfg(not(fir_creek_standalone))]
fn tex(binding: u32, value: &TextureView) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(value),
    }
}
#[cfg(not(fir_creek_standalone))]
fn sampler(binding: u32, value: &Sampler) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::Sampler(value),
    }
}
#[cfg(not(fir_creek_standalone))]
fn group(dev: &Device, layout: &BindGroupLayout, entries: &[BindGroupEntry<'_>]) -> BindGroup {
    dev.create_bind_group(&BindGroupDescriptor {
        label: Some("Fir Creek"),
        layout,
        entries,
    })
}

#[cfg(not(fir_creek_standalone))]
struct Targets {
    size: Extent3d,
    ember_depth: BindGroup,
    depth: TextureView,
    mirror: TextureView,
    composite: BindGroup,
    beams: BindGroup,
    hdr: TextureView,
    glow: TextureView,
    film: Option<(TextureView, BindGroup)>,
}
#[cfg(not(fir_creek_standalone))]
impl Targets {
    fn new(gpu: &Gpu, p: &Programs, effects: &Particles) -> Self {
        let size = gpu.targets.size;
        let half = Extent3d {
            width: (size.width / 2).max(1),
            height: (size.height / 2).max(1),
            depth_or_array_layers: 1,
        };
        let view = |dims, format, samples, usage| {
            attachment(&gpu.device, dims, format, samples, usage).create_view(&Default::default())
        };
        let ember_depth = effects.depth(&gpu.device, &gpu.targets.depth);
        let hdr = view(size, HDR, 1, TextureUsages::TEXTURE_BINDING);
        let depth = view(half, DEPTH, 1, TextureUsages::empty());
        let mirror = view(half, HDR, 1, TextureUsages::TEXTURE_BINDING);
        let glow = view(half, HDR, 1, TextureUsages::TEXTURE_BINDING);
        let beams = group(
            &gpu.device,
            &p.light,
            &[tex(4, &hdr), tex(5, &gpu.targets.depth)],
        );
        let composite = group(
            &gpu.device,
            &p.screen,
            &[
                tex(4, &hdr),
                tex(5, &gpu.targets.depth),
                tex(6, &mirror),
                tex(7, &glow),
            ],
        );
        Self {
            size,
            ember_depth,
            depth,
            mirror,
            composite,
            beams,
            hdr,
            glow,
            film: None,
        }
    }
}
#[cfg(not(fir_creek_standalone))]
fn depth(view: &TextureView) -> RenderPassDepthStencilAttachment<'_> {
    RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations {
            load: LoadOp::Clear(1.),
            store: StoreOp::Store,
        }),
        stencil_ops: None,
    }
}
#[cfg(not(fir_creek_standalone))]
fn colour<'a>(
    view: &'a TextureView,
    resolve_target: Option<&'a TextureView>,
) -> Option<RenderPassColorAttachment<'a>> {
    Some(RenderPassColorAttachment {
        view,
        resolve_target,
        depth_slice: None,
        ops: Operations {
            load: LoadOp::Clear(Color::BLACK),
            store: if resolve_target.is_some() {
                StoreOp::Discard
            } else {
                StoreOp::Store
            },
        },
    })
}
#[cfg(not(fir_creek_standalone))]
pub struct Renderer {
    site: Arc<Site>,
    program: Programs,
    maps: Surfaces,
    atlas: Atlas,
    indirect: indirect::Transfer,
    views: [View; 16],
    targets: Targets,
    effects: Particles,
    stream: stream::Stream,
}
#[cfg(not(fir_creek_standalone))]
impl Renderer {
    pub fn new(gpu: &Gpu, site: Arc<Site>, format: TextureFormat) -> Result<Self> {
        let program = Programs::new(&gpu.device, format);
        let atlas = Atlas::new(&gpu.device, if gpu.look.lean { 1024 } else { 2048 });
        let maps = Surfaces::open(gpu, &site, &program)?;
        let views = views::bind(gpu, &program, &atlas, &maps, &site);
        let stream = stream::Stream::new(gpu, &site)?;
        let effects = Particles::with_fragment(
            &gpu.device,
            &program.module,
            &views[stream::MAIN].uniforms,
            &gpu.air,
            HDR,
            "embers",
        );
        let targets = Targets::new(gpu, &program, &effects);
        let indirect = indirect::Transfer::new(gpu, &program);
        Ok(Self {
            site,
            program,
            maps,
            atlas,
            views,
            targets,
            stream,
            effects,
            indirect,
        })
    }
    pub fn resize(&mut self, gpu: &Gpu) {
        self.targets = Targets::new(gpu, &self.program, &self.effects);
    }
    pub fn triangles(&self) -> [u64; 4] {
        self.stream.triangles()
    }
    pub fn stats(&self, air: &Air) -> Value {
        json!({"shader_parts":shader_sources::PARTS.len(),"stream":self.stream.profile(),"wind":air.stats(),"particles":self.effects.stats(),
            "bounce_maps_bytes":self.indirect.bytes(),"texture_bytes":self.maps.bytes,"shadow_side":self.atlas.size,"placements":self.site.count()})
    }
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        frame: &Frame<'_>,
        target: &TextureView,
        settle: bool,
        probe: Probe<'_>,
    ) -> Result<CommandEncoder> {
        let mut cmd = gpu.device.create_command_encoder(&Default::default());
        let Probe { clocks, omit } = probe;
        let views = Views::new(gpu, &self.site, frame, self.atlas.size);
        let reflect = gpu.bounce == lighting::Bounce::On
            && gpu.reflections != lighting::Reflections::Off
            && gpu.look.planar != Some(false);
        self.stream
            .prepare(gpu, &self.site, &views, reflect, settle)?;
        drop(gpu.air.update(
            &gpu.queue,
            gpu.look.wind,
            frame.seconds,
            frame.focus,
            &frame.moving.gusts,
        ));
        for (i, v) in self.views.iter().enumerate() {
            if i >= 4 && self.atlas.cached {
                break;
            }
            gpu.queue.write_buffer(
                &v.uniforms,
                0,
                &views.bytes(gpu, &self.site, frame, i, reflect, omit),
            );
        }
        stamp(&mut cmd, clocks, 0);
        self.effects.prepare(&gpu.queue, &mut cmd, frame, true);
        stamp(&mut cmd, clocks, 1);
        // The hearth and lantern vary in brightness but neither light moves.
        let end = if self.atlas.cached {
            4
        } else {
            self.views.len()
        };
        for index in stream::NEAR..end {
            let map = if index < 4 {
                &self.atlas.views[index - stream::NEAR]
            } else {
                &self.atlas.camp[index - 4]
            };
            let mut pass = cmd.begin_render_pass(&RenderPassDescriptor {
                label: Some("Forest shadows"),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth(map)),
                ..Default::default()
            });
            if !matches!(
                (index, omit),
                (stream::NEAR, Some(Omit::NearCasters)) | (stream::FAR, Some(Omit::FarCasters))
            ) {
                pass.set_pipeline(&self.program.shadow);
                pass.set_bind_group(0, &self.views[index].group, &[]);
                self.stream.draw(&mut pass, &self.maps, index);
            } else {
                self.stream.skip(index);
            }
            drop(pass);
            if index <= stream::FAR {
                stamp(&mut cmd, clocks, index as u32);
            }
        }
        stamp(&mut cmd, clocks, 4);
        self.atlas.cached = true;
        let illumination = self.indirect.update(
            &mut cmd,
            gpu,
            &self.program,
            &self.views[stream::MAIN],
            &self.maps,
        );
        stamp(&mut cmd, clocks, 5);
        let t = &mut self.targets;
        let lens = views::optical(gpu, frame);
        if lens && t.film.is_none() {
            let film = attachment(&gpu.device, t.size, HDR, 1, TextureUsages::TEXTURE_BINDING)
                .create_view(&Default::default());
            let sample = group(
                &gpu.device,
                &self.program.light,
                &[tex(4, &film), tex(5, &gpu.targets.depth)],
            );
            t.film = Some((film, sample));
        }
        let effects = self.effects.active()
            && gpu.bounce != lighting::Bounce::Only
            && gpu.reflections != lighting::Reflections::Only;
        for index in [stream::MIRROR, stream::MAIN] {
            let reflection = index == stream::MIRROR;
            if reflection && !reflect {
                stamp(&mut cmd, clocks, 6);
                continue;
            }
            let mut pass = cmd.begin_render_pass(&RenderPassDescriptor {
                label: Some(if reflection {
                    "Reflect the banks"
                } else {
                    "Forest"
                }),
                color_attachments: &[if reflection {
                    colour(&t.mirror, None)
                } else {
                    colour(&gpu.targets.msaa, (!effects).then_some(&t.hdr))
                }],
                depth_stencil_attachment: Some(depth(if reflection {
                    &t.depth
                } else {
                    &gpu.targets.depth
                })),
                ..Default::default()
            });
            pass.set_pipeline(if reflection {
                &self.program.reflection
            } else {
                &self.program.scene
            });
            pass.set_bind_group(2, illumination, &[]);
            pass.set_bind_group(0, &self.views[index].group, &[]);
            self.stream.draw(&mut pass, &self.maps, index);
            pass.set_pipeline(if reflection {
                &self.program.sky_reflection
            } else {
                &self.program.sky
            });
            pass.set_bind_group(0, &self.views[index].group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            stamp(&mut cmd, clocks, if reflection { 6 } else { 7 });
        }
        if effects {
            let mut pass = cmd.begin_render_pass(&RenderPassDescriptor {
                label: Some("Soft fire over opaque forest"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &gpu.targets.msaa,
                    resolve_target: Some(&t.hdr),
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &gpu.targets.depth,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(1, &t.ember_depth, &[]);
            self.effects.draw(&mut pass);
        }
        stamp(&mut cmd, clocks, 8);
        let film = t.film.as_ref().filter(|_| lens);
        let develop = film.map_or((target, &self.program.finish, &t.composite), |(view, _)| {
            (view, &self.program.film, &t.composite)
        });
        let expose = film.map(|(_, bind)| (target, &self.program.focus, bind));
        let scatter = (gpu.post != lighting::Post::Off
            && gpu.bounce != lighting::Bounce::Only
            && gpu.reflections != lighting::Reflections::Only)
            .then_some((&t.glow, &self.program.beams, &t.beams));
        for (index, stage) in [scatter, Some(develop), expose].into_iter().enumerate() {
            if index == 1 {
                stamp(&mut cmd, clocks, 9);
            }
            let Some((view, program, binding)) = stage else {
                continue;
            };
            let mut pass = cmd.begin_render_pass(&RenderPassDescriptor {
                label: Some("Scattering and water"),
                color_attachments: &[colour(view, None)],
                ..Default::default()
            });
            pass.set_pipeline(program);
            pass.set_bind_group(0, &self.views[stream::MAIN].group, &[]);
            pass.set_bind_group(1, binding, &[]);
            pass.draw(0..3, 0..1);
        }
        stamp(&mut cmd, clocks, 10);
        Ok(cmd)
    }
}
