use super::*;
mod indirect;
use audit::Recording;
use graph::*;
pub(super) use indirect::Indirect;
use std::cell::RefCell;
use tables::{Handle, Source};
use targets::{EMBER_DEPTH, MAIN_DEPTH, MIRROR_DEPTH};
use trace::{Key, Trace};

type List = ID3D12GraphicsCommandList;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SurfaceClass {
    Terrain,
    Plants,
    Prop,
}

// The last float packs an integral material kind and a fractional LOD blend.
// Only specialize a batch when every instance takes the same shader path.
fn classify(instances: &[[u8; 64]], layered: bool) -> Result<SurfaceClass> {
    let mut has_ground = false;
    let mut all_ground = true;
    let mut all_plants = true;
    for row in instances {
        let style = f32::from_le_bytes(row[60..].try_into().unwrap());
        ensure!(
            (0.0..17.0).contains(&style),
            "Invalid forest instance style"
        );
        has_ground |= style < 1.;
        all_ground &= style < 1.;
        all_plants &= (2.0..9.0).contains(&style);
    }
    if has_ground {
        ensure!(
            layered && all_ground,
            "Terrain requires a dedicated four-layer draw"
        );
        Ok(SurfaceClass::Terrain)
    } else if all_plants && !instances.is_empty() {
        Ok(SurfaceClass::Plants)
    } else {
        Ok(SurfaceClass::Prop)
    }
}

const BINS: usize = 46;

#[derive(Default)]
pub(super) struct Packets {
    bins: Vec<Vec<Packet>>,
}

impl Packets {
    fn prepare(&mut self, colour: bool, count: usize) {
        if self.bins.is_empty() {
            self.bins
                .resize_with(if colour { BINS } else { 1 }, Vec::new);
        }
        for bin in &mut self.bins {
            // Avoid retaining a full view in every bin after a long camera move.
            let floor = (count / 4).max(1024);
            if bin.capacity() > floor && bin.len() < bin.capacity() / 4 {
                bin.shrink_to(floor.max(bin.len() * 2));
            }
            bin.clear();
        }
        if !colour {
            self.bins[0].reserve(count);
        }
    }
}

fn word(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..][..4].try_into().unwrap())
}

#[derive(Clone, Copy)]
struct Camera {
    eye: [f32; 3],
    forward: [f32; 3],
}

impl Camera {
    fn new(bytes: &[u8]) -> Self {
        // These are the first and fourth vec4s in the woodland camera uniform.
        Self {
            eye: [0, 4, 8].map(|offset| word(bytes, offset)),
            forward: [48, 52, 56].map(|offset| word(bytes, offset)),
        }
    }

    fn bin(self, instances: &[[u8; 64]]) -> usize {
        // Sample a few origins in long runs. This key only affects submission
        // order, never visibility, batching, or the depth test.
        let depth = |row: &[u8; 64]| {
            let origin = [12, 28, 44].map(|off| word(row, off));
            (origin[0] - self.eye[0]) * self.forward[0]
                + (origin[1] - self.eye[1]) * self.forward[1]
                + (origin[2] - self.eye[2]) * self.forward[2]
        };
        let mut z = depth(&instances[0]);
        if instances.len() > 1 {
            z = z.min(depth(&instances[instances.len() - 1]));
        }
        if instances.len() > 2 {
            z = z.min(depth(&instances[instances.len() / 2]));
        }
        ((z * 0.25) as usize).min(BINS - 1)
    }
}

struct Packet {
    source: u32,
    class: SurfaceClass,
    vb: D3D12_VERTEX_BUFFER_VIEW,
    ib: D3D12_INDEX_BUFFER_VIEW,
    material: usize,
    instances: Range<u32>,
}

pub(super) struct Probe {
    gpu: counters::Counters,
    order: RefCell<Vec<(usize, u32)>>,
}

impl Probe {
    pub fn new(device: &ID3D12Device, frame: &Frame<'_>) -> Result<Self> {
        let count = frame.draws[..4]
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 1 || frame.reflect)
            .try_fold(0usize, |n, (_, draws)| n.checked_add(draws.len()))
            .context("Draw count overflow")?;
        Ok(Self {
            gpu: counters::Counters::new(device, count)?,
            order: RefCell::new(Vec::with_capacity(count)),
        })
    }

    /// # Safety
    /// The fence covering the resolve on this object's command list must be complete.
    pub unsafe fn read(self, frame: &Frame<'_>, frequency: u64) -> Result<Vec<DrawStats>> {
        // SAFETY: The caller has waited for the submission fence.
        let rows = unsafe { self.gpu.read(frequency)? };
        let order = self.order.into_inner();
        ensure!(rows.len() == order.len(), "Incomplete draw queries");
        rows.into_iter()
            .zip(order)
            .map(|(q, (view, index))| {
                let item = &frame.draws[view][index as usize];
                let indices = (item.indices.end - item.indices.start) / 4;
                let instances = u64::from(item.instances.end - item.instances.start);
                ensure!(
                    q.ia_primitives == indices / 3 * instances,
                    "Draw primitive count disagrees with submitted range"
                );
                Ok(DrawStats {
                    view,
                    key: item.key,
                    material: item.material.to_owned(),
                    instances,
                    vertices: (item.vertices.end - item.vertices.start) / 36,
                    indices,
                    ia_vertices: q.ia_vertices,
                    ia_primitives: q.ia_primitives,
                    vs_invocations: q.vs_invocations,
                    clipped_primitives: q.clipped_primitives,
                    ps_invocations: q.ps_invocations,
                    ns: q.ns,
                })
            })
            .collect()
    }
}

struct ContextState<'a> {
    slots: &'a SlotData,
    programs: &'a [Pipeline],
    accumulate: Option<&'a Pipeline>,
    post: tables::PostTables,
    tables: &'a Tables,
    assets: &'a Assets,
    material_flags: u64,
    draws: &'a [Packets; 5],
    batches: Option<(&'a Indirect, usize)>,
    probe: Option<&'a Probe>,
    trace: Option<(&'a Trace, &'a Frame<'a>)>,
    gi: usize,
    instances: u32,
}

fn packets(d: &ID3D12Device, slot: &mut Slot, scene: &mut State, frame: &Frame<'_>) -> Result<()> {
    let passes = &mut scene.packets;
    let instances = frame.instances.as_chunks::<64>().0;
    scene.pages.begin(slot, frame.resident);
    scene.pages.start_pages(d, slot, frame)?;
    for (i, draws) in frame.draws.iter().enumerate() {
        let camera = (i < 2).then(|| Camera::new(&frame.cameras[i]));
        let out = &mut passes[i];
        out.prepare(camera.is_some(), draws.len());
        for (source, item) in draws.iter().enumerate() {
            ensure!(
                item.instances.start < item.instances.end
                    && item.instances.end as usize <= instances.len(),
                "Invalid instance range"
            );
            let material = *scene
                .assets
                .by_name
                .get(item.material)
                .with_context(|| format!("Missing material {}", item.material))?;
            let base = scene.pages.get(d, slot, item)?;
            let vb = D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: base + item.vertices.start,
                SizeInBytes: (item.vertices.end - item.vertices.start) as u32,
                StrideInBytes: 36,
            };
            let ib = D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: base + item.indices.start,
                SizeInBytes: (item.indices.end - item.indices.start) as u32,
                Format: DXGI_FORMAT_R32_UINT,
            };
            let (bin, class) = if let Some(camera) = camera {
                let rows = &instances[item.instances.start as usize..item.instances.end as usize];
                (
                    camera.bin(rows),
                    classify(rows, scene.assets.sets[material].layered)?,
                )
            } else {
                (0, SurfaceClass::Prop)
            };
            out.bins[bin].push(Packet {
                source: source.try_into()?,
                class,
                vb,
                ib,
                material,
                instances: item.instances.clone(),
            });
        }
    }
    scene.pages.finish_uploads(&slot.list);
    Ok(())
}

fn mark(slot: &mut Slot, enabled: bool) {
    if enabled {
        slot.stamps.mark(&slot.list);
    }
}

impl ContextState<'_> {
    fn commands<'a>(&'a self, list: &'a List) -> Recording<'a> {
        Recording::new(list, self.trace.map(|(trace, _)| trace))
    }

    fn trace_pass(&self, name: &'static str, uses: &[(Key, Region, Usage)]) {
        if let Some((trace, _)) = self.trace {
            trace.pass(name);
            for &(resource, range, usage) in uses {
                trace.access(resource, range, usage);
            }
        }
    }
    fn camera(&self, i: usize) -> u64 {
        address(&self.slots.uniforms) + (i * CAMERA_STEP) as u64
    }
    fn graphics(&self, list: &List, pass: Pass, view: usize) -> &Pipeline {
        let p = if pass == Pass::Accumulate {
            self.accumulate.expect("History pass requires a pipeline")
        } else {
            &self.programs[crate::forest::program_index(pass, view, self.programs.len())]
        };
        if let Some((trace, _)) = self.trace {
            trace.inspect(|a| {
                a.invalidate_shader();
                Ok(())
            });
        }
        // SAFETY: The root signature was built from this program's binding
        // map. Each frame-local camera starts on a 256-byte boundary.
        unsafe {
            list.SetPipelineState(&p.state);
            list.SetGraphicsRootSignature(&p.root);
            if let Some(c) = p.bindings.camera {
                list.SetGraphicsRootConstantBufferView(c, self.camera(view));
            }
            if let Some(c) = p.bindings.previous {
                list.SetGraphicsRootConstantBufferView(c, self.camera(0));
            }
        }
        p
    }
    fn bind_graphics<const OBSERVE: bool>(
        &self,
        list: &List,
        p: &Pipeline,
        view: usize,
        table: Handle,
    ) {
        // SAFETY: The descriptor table is immutable for this target set.
        unsafe {
            list.SetGraphicsRootDescriptorTable(p.bindings.srv_table, table.raw);
        }
        if OBSERVE && let Some((trace, _)) = self.trace {
            trace.bind(self.assets, table, p, view, false);
        }
    }

    fn triangle(&self, list: &List, pass: Pass, view: usize, table: Handle) {
        let p = self.graphics(list, pass, view);
        self.bind_graphics::<true>(list, p, view, table);
        // SAFETY: All fullscreen stages generate positions from the vertex index.
        unsafe {
            if let Some((trace, _)) = self.trace {
                trace.draw();
            }
            list.DrawInstanced(3, 1, 0, 0);
        }
    }
    fn geometry(&self, list: &List, pass: Pass, view: usize) {
        if self.trace.is_some() {
            self.geometry_record::<true>(list, pass, view);
        } else {
            self.geometry_record::<false>(list, pass, view);
        }
    }

    fn geometry_record<const DIAGNOSTIC: bool>(&self, list: &List, pass: Pass, view: usize) {
        let mut current = None;
        let inst = D3D12_VERTEX_BUFFER_VIEW {
            BufferLocation: address(&self.slots.instances),
            SizeInBytes: self.instances,
            StrideInBytes: 64,
        };
        // SAFETY: Packets reference bounds-checked page slices and instance
        // ranges. Material indices address the same immutable, aligned slots as
        // the descriptor tables. All referenced buffers live through submission.
        unsafe {
            list.IASetVertexBuffers(1, Some(&[inst]));
            let mut bind = |material: usize, class: SurfaceClass| {
                let handle = if pass == Pass::Shadow {
                    self.tables.shadow[material]
                } else {
                    self.tables.model[material][self.gi]
                };
                let flags = self.material_flags + (material * data::FLAGS_STEP) as u64;
                let material = &self.assets.sets[material];
                let variant = match (pass, class) {
                    (Pass::Shadow, _) if material.solid => Pass::SolidShadow,
                    (Pass::Scene, SurfaceClass::Plants) => Pass::Plants,
                    (Pass::Reflection, SurfaceClass::Plants) => Pass::PlantsMirror,
                    (Pass::Scene, SurfaceClass::Terrain) => Pass::Terrain,
                    (Pass::Reflection, SurfaceClass::Terrain) => Pass::TerrainMirror,
                    _ => pass,
                };
                let p = match current {
                    Some((previous, pipeline)) if previous == variant => pipeline,
                    _ => {
                        let pipeline = self.graphics(list, variant, view);
                        current = Some((variant, pipeline));
                        pipeline
                    }
                };
                list.SetGraphicsRootConstantBufferView(
                    p.bindings.material.expect("Model flags"),
                    flags,
                );
                self.bind_graphics::<DIAGNOSTIC>(list, p, view, handle);
            };
            let mut cursor = self
                .batches
                .map(|(commands, slot)| commands.cursor(slot, view));
            let mut last = None;
            let mut packets = self.draws[view.min(4)].bins.iter().flatten().enumerate();
            while let Some((index, draw)) = packets.next() {
                if last != Some((draw.material, draw.class)) {
                    bind(draw.material, draw.class);
                    last = Some((draw.material, draw.class));
                }
                if let Some(count) = cursor.as_mut().and_then(|c| c.execute(index, list)) {
                    // The head was consumed above. Advance through the rest of this run.
                    let tail = packets.nth(count - 2);
                    debug_assert!(tail.is_some());
                    continue;
                }
                if DIAGNOSTIC && let Some((trace, frame)) = self.trace {
                    trace.indexed(
                        &frame.draws[view.min(4)][draw.source as usize],
                        draw.material,
                    );
                }
                list.IASetVertexBuffers(0, Some(&[draw.vb]));
                list.IASetIndexBuffer(Some(&draw.ib));
                if let Some(probe) = self.probe {
                    probe.order.borrow_mut().push((view, draw.source));
                    probe.gpu.begin(list);
                }
                if DIAGNOSTIC && let Some((trace, _)) = self.trace {
                    trace.draw();
                }
                list.DrawIndexedInstanced(
                    draw.ib.SizeInBytes / 4,
                    draw.instances.end - draw.instances.start,
                    0,
                    0,
                    draw.instances.start,
                );
                if let Some(probe) = self.probe {
                    probe.gpu.end(list);
                }
            }
        }
    }
    fn simulate(&self, list: &List, t: &Targets, i: usize, jobs: u32) {
        let p = &self.programs[Pass::SimulateEffects as usize];
        if let Some((trace, _)) = self.trace {
            trace.pass("simulate_particles");
        }
        let table = self.tables.simulate[i];
        // Buffers decay to COMMON across ExecuteCommandLists calls. The
        // UAV-to-SRV transition orders compute writes before sprite reads.
        self.commands(list).transition(
            &t.sprites,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        );
        // SAFETY: CPU validation guarantees disjoint output spans within the
        // raw UAV. The input table belongs to this frame's retired slot.
        unsafe {
            list.SetPipelineState(&p.state);
            list.SetComputeRootSignature(&p.root);
            list.SetComputeRootConstantBufferView(p.bindings.camera.unwrap(), self.camera(0));
            list.SetComputeRootDescriptorTable(p.bindings.srv_table, table.raw);
            list.SetComputeRootDescriptorTable(
                p.bindings.uav_table.unwrap(),
                self.tables.particle_output,
            );
            if let Some((trace, _)) = self.trace {
                trace.bind(self.assets, table, p, 0, true);
                trace.sprites();
                trace.dispatch(&t.sprites);
            }
            list.Dispatch(jobs, 1, 1);
        }
        self.commands(list).transition(
            &t.sprites,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        );
    }
    fn shadows(&self, slot: &mut Slot, t: &mut Targets, stamps: bool) {
        t.sun
            .set(self.commands(&slot.list), D3D12_RESOURCE_STATE_DEPTH_WRITE);
        viewport(&slot.list, [t.shadow_side; 2]);
        for k in 0..2 {
            self.trace_pass(
                if k == 0 { "shadow_near" } else { "shadow_far" },
                &[(Source::Sun.into(), Region::layer(k as u16), CLEAR_DEPTH)],
            );
            let depth = t.dsv.cpu(k);
            self.commands(&slot.list).targets(&[], Some(depth));
            self.commands(&slot.list).clear_depth(depth);
            self.geometry(&slot.list, Pass::Shadow, 2 + k as usize);
            mark(slot, stamps);
        }
        t.sun.set(self.commands(&slot.list), SAMPLED);
        if !t.lights_ready {
            viewport(&slot.list, [t.shadow_side / 4; 2]);
            for face in 0..12 {
                self.trace_pass(
                    "shadow_local_face",
                    &[(
                        Source::Local.into(),
                        Region::layer(face as u16),
                        CLEAR_DEPTH,
                    )],
                );
                let depth = t.dsv.cpu(2 + face);
                self.commands(&slot.list).targets(&[], Some(depth));
                self.commands(&slot.list).clear_depth(depth);
                self.geometry(&slot.list, Pass::Shadow, 4 + face as usize);
            }
            t.local.set(self.commands(&slot.list), SAMPLED);
            t.lights_ready = true;
        }
        mark(slot, stamps);
    }
    fn indirect(&self, list: &List, t: &mut Targets) {
        viewport(list, [t.bounce_side; 2]);
        for (i, pass) in [Pass::BounceSource, Pass::Gather, Pass::ReturnLight]
            .into_iter()
            .enumerate()
            .take(self.gi + 1)
        {
            self.trace_pass(
                ["bounce_source", "bounce_gather", "bounce_return"][i],
                &[(Source::Bounce(i as u8).into(), Region::Whole, CLEAR_COLOUR)],
            );
            let target = &mut t.bounce[i];
            target.begin(self.commands(list));
            self.commands(list).targets(&[target.rtv], None);
            self.triangle(list, pass, 0, self.tables.light[i]);
            target.sample(self.commands(list));
        }
    }
    fn reflect(&self, list: &List, t: &mut Targets) {
        viewport(list, t.half);
        self.trace_pass(
            "reflection",
            &[
                (Source::Reflection.into(), Region::Whole, CLEAR_COLOUR),
                (Key::ReflectionDepth, Region::Whole, CLEAR_DEPTH),
            ],
        );
        t.reflection.begin(self.commands(list));
        let depth = t.dsv.cpu(MIRROR_DEPTH);
        self.commands(list)
            .targets(&[t.reflection.rtv], Some(depth));
        self.commands(list).clear_depth(depth);
        self.geometry(list, Pass::Reflection, 1);
        self.triangle(list, Pass::ReflectionSky, 1, self.tables.sky);
        t.reflection.sample(self.commands(list));
    }
    fn main(&self, list: &List, t: &mut Targets) {
        viewport(list, t.size);
        t.depth
            .set(self.commands(list), D3D12_RESOURCE_STATE_DEPTH_WRITE);
        self.trace_pass(
            "main",
            &[
                (Key::Msaa, Region::Whole, CLEAR_COLOUR),
                (Source::Depth.into(), Region::Whole, CLEAR_DEPTH),
            ],
        );
        t.msaa.begin(self.commands(list));
        let depth = t.dsv.cpu(MAIN_DEPTH);
        if let Some(history) = &mut t.history {
            let motion = &mut history.motion;
            let targets = [t.msaa.rtv, motion.rtv];
            if let Some((trace, _)) = self.trace {
                trace.access(Source::Motion, Region::Whole, CLEAR_COLOUR);
            }
            motion.begin(self.commands(list));
            self.commands(list).targets(&targets, Some(depth));
        } else {
            self.commands(list).targets(&[t.msaa.rtv], Some(depth));
        }
        self.commands(list).clear_depth(depth);
        self.geometry(list, Pass::Scene, 0);
        if let Some(history) = &mut t.history {
            let motion = &mut history.motion;
            self.commands(list).targets(&[t.msaa.rtv], Some(depth));
            motion.sample(self.commands(list));
        }
        self.triangle(list, Pass::Sky, 0, self.tables.sky);
    }
    fn resolve(&self, list: &List, t: &mut Targets, sprites: u32) {
        t.depth.set(
            self.commands(list),
            D3D12_RESOURCE_STATE_DEPTH_READ | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        );
        if sprites > 0 {
            self.commands(list)
                .targets(&[t.msaa.rtv], Some(t.dsv.cpu(EMBER_DEPTH)));
            let p = self.graphics(list, Pass::Embers, 0);
            self.trace_pass(
                "draw_particles",
                &[
                    (Key::Msaa, Region::Whole, BLEND_COLOUR),
                    (Source::Depth.into(), Region::Whole, DEPTH_TEST),
                ],
            );
            self.bind_graphics::<true>(list, p, 0, self.tables.fire);
            // SAFETY: DSV is read-only while the pixel shader samples its
            // depth. The compute stage initialized each admitted sprite.
            unsafe {
                if let Some((trace, _)) = self.trace {
                    trace.draw();
                }
                list.DrawInstanced(6, sprites, 0, 0);
                if let Some(state) = &p.remaining_samples {
                    // Only the PSO sample mask changes. All descriptors and
                    // the root signature stay bound until both draws finish.
                    list.SetPipelineState(state);
                    if let Some((trace, _)) = self.trace {
                        trace.draw();
                    }
                    list.DrawInstanced(6, sprites, 0, 0);
                }
            }
        }
        self.trace_pass(
            "resolve_hdr",
            &[
                (Key::Msaa, Region::Whole, RESOLVE_FROM),
                (Source::Hdr.into(), Region::Whole, RESOLVE_TO),
            ],
        );
        t.msaa
            .image
            .set(self.commands(list), D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
        t.hdr
            .set(self.commands(list), D3D12_RESOURCE_STATE_RESOLVE_DEST);
        self.commands(list)
            .resolve(&t.hdr.texture.raw, &t.msaa.image.texture.raw);
        t.hdr.set(self.commands(list), SAMPLED);
    }
    fn history(&self, list: &List, output: &mut targets::Colour, table: Handle) {
        output.begin(self.commands(list));
        self.commands(list).targets(&[output.rtv], None);
        self.triangle(list, Pass::Accumulate, 0, table);
        output.sample(self.commands(list));
    }
    fn scatter(&self, list: &List, t: &mut Targets) {
        viewport(list, t.half);
        self.trace_pass(
            "scatter",
            &[(Source::Glow.into(), Region::Whole, CLEAR_COLOUR)],
        );
        t.glow.begin(self.commands(list));
        self.commands(list).targets(&[t.glow.rtv], None);
        self.triangle(list, Pass::Scatter, 0, self.post.scatter);
        t.glow.sample(self.commands(list));
    }
    fn finish(
        &self,
        list: &List,
        t: &mut Targets,
        surface: Option<&Surface>,
        lens: bool,
    ) -> Result<()> {
        viewport(list, t.size);
        if lens {
            self.trace_pass(
                "film",
                &[(Source::Film.into(), Region::Whole, CLEAR_COLOUR)],
            );
            t.film.begin(self.commands(list));
            self.commands(list).targets(&[t.film.rtv], None);
            self.triangle(list, Pass::Film, 0, self.post.develop);
            t.film.sample(self.commands(list));
        }
        let back = if let Some(surface) = surface {
            Some(surface.current()?.context("Surface suspended")?)
        } else {
            None
        };
        self.trace_pass(if lens { "focus" } else { "finish" }, &[]);
        let output = if let Some(b) = back {
            if let Some((trace, _)) = self.trace {
                trace.back_buffer(&b.resource, b.rtv);
            }
            self.commands(list).transition(
                &b.resource,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            b.rtv
        } else {
            let dest = t.output.as_mut().context("Missing offscreen target")?;
            if let Some((trace, _)) = self.trace {
                trace.access(Key::Offscreen, Region::Whole, CLEAR_COLOUR);
            }
            dest.begin(self.commands(list));
            dest.rtv
        };
        self.commands(list).targets(&[output], None);
        if lens {
            self.triangle(list, Pass::Focus, 0, self.tables.focus);
        } else {
            self.triangle(list, Pass::Finish, 0, self.post.develop);
        }
        if let Some(b) = back {
            self.trace_pass(
                "prepare_present",
                &[(Key::BackBuffer, Region::Whole, PRESENT)],
            );
            self.commands(list).transition(
                &b.resource,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_PRESENT,
            );
            self.commands(list).present(&b.resource);
        }
        Ok(())
    }
}

pub(super) fn record(
    s: &mut State,
    d: &ID3D12Device,
    slot: &mut Slot,
    i: usize,
    frame: &Frame<'_>,
    options: RenderOptions,
    trace: Option<&Trace>,
) -> Result<Option<transfer::Readback>> {
    let gi = frame.bounce_passes.unwrap_or(0) as usize;
    ensure!(gi <= 2, "Invalid bounce pass count");
    s.slots[i].write(
        d,
        frame,
        !s.targets.lights_ready,
        s.accumulate.as_ref().map(|_| &mut s.history),
    )?;
    let time = options.timestamp_row.is_some();
    mark(slot, time);
    s.targets.inputs(i, slot, frame.wind, trace)?;
    mark(slot, time);
    s.pages.measuring = options.measure_stream;
    s.pages.start_slot(i);
    let previous = trace.map(|_| s.pages.logical_pages());
    packets(d, slot, s, frame)?;
    if let Some(commands) = &mut s.commands {
        commands.upload(d, i, &s.packets, frame.reflect, !s.targets.lights_ready)?;
    }
    if let (Some(trace), Some(previous)) = (trace, previous) {
        trace.pages(&previous, s.pages.logical_pages(), &s.pages.work);
    }
    let ctx = ContextState {
        slots: &s.slots[i],
        programs: &s.programs,
        accumulate: s.accumulate.as_ref(),
        post: s.tables.post[s.history.next],
        tables: &s.tables,
        assets: &s.assets,
        material_flags: address(&s.material_flags),
        draws: &s.packets,
        batches: s.commands.as_ref().map(|commands| (commands, i)),
        probe: s.probe.as_ref(),
        trace: trace.map(|t| (t, frame)),
        gi,
        instances: frame.instances.len() as u32,
    };
    let t = &mut s.targets;
    // SAFETY: All root descriptor tables below refer to this single live heap.
    unsafe {
        slot.list
            .SetDescriptorHeaps(&[Some(ctx.tables.heap.raw.clone())]);
    }
    mark(slot, time);
    if frame.sprites > 0 {
        ctx.simulate(&slot.list, t, i, (frame.jobs.len() / JOB_BYTES) as u32);
    }
    mark(slot, time);
    ctx.shadows(slot, t, time);
    if frame.bounce_passes.is_some() {
        ctx.indirect(&slot.list, t);
    }
    mark(slot, time);
    if frame.reflect {
        ctx.reflect(&slot.list, t);
    }
    mark(slot, time);
    ctx.main(&slot.list, t);
    let particles = if frame.draw_particles {
        frame.sprites
    } else {
        0
    };
    if particles > 0 {
        mark(slot, time);
    }
    ctx.resolve(&slot.list, t, particles);
    if particles == 0 {
        mark(slot, time);
    }
    mark(slot, time);
    if let Some(pair) = &mut t.history {
        let table = ctx.post.accumulate.context("Missing history table")?;
        ctx.trace_pass(
            "history_accumulate",
            &[(
                Source::HistoryColour(s.history.next as u8).into(),
                Region::Whole,
                CLEAR_COLOUR,
            )],
        );
        ctx.history(&slot.list, &mut pair.colour[s.history.next], table);
        s.history.next ^= 1;
        mark(slot, time);
    }
    if frame.scatter {
        ctx.scatter(&slot.list, t);
    }
    mark(slot, time);
    ctx.finish(&slot.list, t, s.surface.as_ref(), frame.optical)?;
    mark(slot, time);
    if let Some(probe) = &s.probe {
        probe.gpu.resolve(&slot.list)?;
    }
    if options.capture {
        if let Some(trace) = trace {
            trace.pass("readback_output");
            trace.access(Key::Offscreen, Region::Whole, COPY_FROM);
            trace.transfer_buffer(
                Key::Readback,
                u64::from(t.size[0]) * u64::from(t.size[1]) * 4,
                false,
            );
        }
        let output = t.output.as_mut().context("Missing offscreen output")?;
        let commands = ctx.commands(&slot.list);
        output.image.set(commands, D3D12_RESOURCE_STATE_COPY_SOURCE);
        Ok(Some(commands.readback(d, &output.image.texture.raw)?))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bins_follow_the_view_axis_and_bound_widely_spaced_runs() {
        let mut view = [0; CAMERA_BYTES];
        view[4..8].copy_from_slice(&10f32.to_le_bytes());
        view[52..56].copy_from_slice(&(-1f32).to_le_bytes());
        let camera = Camera::new(&view);
        let row = |y: f32| {
            let mut data = [0; 64];
            data[28..32].copy_from_slice(&y.to_le_bytes());
            data
        };
        assert_eq!(camera.bin(&[row(12.)]), 0);
        assert_eq!(camera.bin(&[row(6.1)]), 0);
        assert_eq!(camera.bin(&[row(6.)]), 1);
        assert_eq!(camera.bin(&[row(-500.)]), BINS - 1);
        assert_eq!(camera.bin(&[row(-20.), row(-2.)]), 3);
        assert_eq!(camera.bin(&[row(-20.), row(2.), row(-20.)]), 2);
        view[52..56].copy_from_slice(&1f32.to_le_bytes());
        assert_eq!(Camera::new(&view).bin(&[row(22.)]), 3);
    }

    #[test]
    fn variants_preserve_fractional_lod_and_mixed_batches() -> Result<()> {
        let row = |style: f32| {
            let mut data = [0; 64];
            data[60..].copy_from_slice(&style.to_le_bytes());
            data
        };
        assert_eq!(classify(&[row(0.)], true)?, SurfaceClass::Terrain);
        assert_eq!(
            classify(&[row(2.5), row(8.75)], false)?,
            SurfaceClass::Plants
        );
        assert_eq!(classify(&[row(3.), row(9.)], false)?, SurfaceClass::Prop);
        assert_eq!(classify(&[row(16.)], true)?, SurfaceClass::Prop);
        assert!(classify(&[row(0.)], false).is_err());
        assert!(classify(&[row(0.), row(1.)], true).is_err());
        assert!(classify(&[row(f32::NAN)], true).is_err());
        Ok(())
    }
}
