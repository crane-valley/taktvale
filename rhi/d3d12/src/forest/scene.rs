//! One shared forest workload, recorded directly into the D3D12 direct queue.
mod audit;
mod counters;
mod data;
mod draw;
mod graph;
mod history;
#[cfg(test)]
mod normal_tests;
#[cfg(test)]
mod particle_tests;
mod tables;
mod targets;
mod trace;
use super::{
    Variant, library,
    objects::*,
    pipeline::{HDR, MSAA, Pass, Pipeline},
    preparation::{Preparation, Ready},
};
use crate::{
    IN_FLIGHT, Options, Presentation,
    platform::Platform,
    queue::{Lifetime, Queue, RetireCpu, Slot},
    resource::buffer,
    surface::{self, Surface},
    transfer,
};
use anyhow::{Context, Result, ensure};
use data::{Assets, Pages, SlotData};
use raw_window_handle::HasWindowHandle;
use serde_json::{Value, json};
use std::{mem::ManuallyDrop, ops::Range, sync::Arc, time::Instant};
use tables::Tables;
use targets::Targets;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

const OFFSCREEN: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
const CAMERAS: usize = 16;
const CAMERA_BYTES: usize = 432;
const CAMERA_STEP: usize = 512;
const JOB_BYTES: usize = 144;
const MAX_JOBS: usize = 256;
const MAX_SPRITES: u32 = 4096;
const SPRITE_BYTES: u64 = 64;

pub struct Image<'a> {
    pub size: [u32; 2],
    pub mips: u32,
    pub data: &'a [u8],
}

pub struct Material<'a> {
    pub key: &'a str,
    pub side: u32,
    pub mips: u32,
    pub layers: u32,
    /// BC3 sRGB, BC5 and BC3 linear. Layer-major, then largest to smallest mip.
    pub maps: [&'a [u8]; 3],
    pub flags: [u8; 16],
}

/// Keys stay bound to immutable page content for the lifetime of one scene.
pub struct MeshDraw<'a> {
    pub key: u64,
    pub page: &'a Arc<Vec<u8>>,
    pub material: &'a str,
    pub vertices: Range<u64>,
    pub indices: Range<u64>,
    pub instances: Range<u32>,
}

pub struct Frame<'a> {
    pub instances: &'a [u8],
    /// Main, reflection, near sun, far sun, and shared local-light casters.
    pub draws: [&'a [MeshDraw<'a>]; 5],
    pub resident: &'a [u64],
    /// Four live views plus twelve local views on the first frame only.
    pub cameras: &'a [Vec<u8>],
    pub wind: Option<&'a [u8]>,
    pub jobs: &'a [u8],
    pub sprites: u32,
    pub draw_particles: bool,
    pub reflect: bool,
    pub bounce_passes: Option<u8>,
    pub scatter: bool,
    pub optical: bool,
}

#[derive(Clone, Copy, Default)]
pub struct RenderOptions {
    pub timestamp_row: Option<usize>,
    pub measure_stream: bool,
    /// Collect indexed draws on one warmed, synchronous offscreen submission.
    pub measure_draws: bool,
    pub wait: bool,
    pub capture: bool,
}

#[derive(Default, Clone, Copy)]
pub struct PageWork {
    pub pages: u32,
    pub bytes: u64,
    pub upload_ns: u64,
    pub dynamic_pages: u32,
    pub arena_pages: u32,
    pub arena_bytes: u64,
    pub upload_cpu: MeshUploadCpu,
    pub index_ns: u64,
}

pub struct MeasuredFrame {
    pub row: usize,
    pub wind_ns: u64,
    pub pages_ns: u64,
    pub history_ns: Option<u64>,
    /// Keep the ten draw stages and their sum comparable to the wgpu trace.
    pub passes_ns: [u64; 11],
}

impl MeasuredFrame {
    fn from_intervals(row: usize, ns: &[u64]) -> Result<Self> {
        ensure!(
            matches!(ns.len(), 12 | 13),
            "Incomplete direct queue timing"
        );
        let mut passes_ns = [0; 11];
        // Preserve the aggregate and existing columns. Expose the extra
        // operation as a breakdown of the HDR work before final composition.
        passes_ns[..8].copy_from_slice(&ns[2..10]);
        passes_ns[8] = ns[10..ns.len() - 1].iter().sum();
        passes_ns[9] = ns[ns.len() - 1];
        passes_ns[10] = ns[2..].iter().sum();
        Ok(Self {
            row,
            wind_ns: ns[0],
            pages_ns: ns[1],
            history_ns: (ns.len() == 13).then_some(ns[10]),
            passes_ns,
        })
    }
}

/// One indexed draw in submission order. The timestamp interval contains
/// measurement commands. Use normal traces for frame-time comparisons.
pub struct DrawStats {
    pub view: usize,
    pub key: u64,
    pub material: String,
    pub instances: u64,
    pub vertices: u64,
    pub indices: u64,
    pub ia_vertices: u64,
    pub ia_primitives: u64,
    pub vs_invocations: u64,
    pub clipped_primitives: u64,
    pub ps_invocations: u64,
    pub ns: u64,
}

pub struct Submission {
    pub encoded: Instant,
    pub submitted: Instant,
    pub presented: Instant,
    pub presentation: Option<Presentation>,
    pub pixels: Option<Vec<u8>>,
    pub page_work: PageWork,
    pub retire_after: Option<RetireCpu>,
    pub indexed: Vec<DrawStats>,
    /// Present only when the caller requested a one-frame command-graph diagnostic.
    pub graph: Option<Value>,
}

#[derive(Default)]
struct UploadResources {
    assets: Assets,
    staging: transfer::MaterialStaging,
}

pub struct Upload {
    preparation: Option<Preparation>,
    inner: Lifetime<UploadResources>,
    bytes: usize,
    aborted: bool,
    temporal: bool,
    streaming: bool,
    use_indirect: bool,
    split_particles: bool,
}

impl Upload {
    pub fn new(options: Options) -> Result<Self> {
        Self::from_platform(Platform::open(options)?)
    }

    pub(super) fn from_platform(platform: Platform) -> Result<Self> {
        let mut queue = Queue::new(&platform.device)?;
        queue.start()?;
        Ok(Self {
            preparation: None,
            inner: Lifetime {
                platform,
                queue: ManuallyDrop::new(queue),
                resources: ManuallyDrop::new(UploadResources::default()),
            },
            bytes: 0,
            aborted: false,
            temporal: false,
            streaming: false,
            use_indirect: false,
            split_particles: false,
        })
    }

    /// Hint that the camera visits new parts of the scene after warmup.
    pub fn reserve_streaming_meshes(&mut self, on: bool) {
        self.streaming = on;
    }

    /// Select CPU-built ExecuteIndirect batches before opening the scene.
    pub fn enable_indirect(&mut self, on: bool) {
        self.use_indirect = on;
    }

    /// Blend sprites twice with disjoint sample masks for repeat comparisons.
    pub fn split_particle_samples(&mut self, on: bool) {
        self.split_particles = on;
    }

    pub fn enable_history(&mut self, on: bool) {
        self.temporal = on;
    }

    fn variant(&self, lean: bool, windowed: bool) -> Variant {
        Variant {
            full: !lean,
            temporal: self.temporal,
            split_particles: self.split_particles,
            format: if windowed { surface::OUTPUT } else { OFFSCREEN },
        }
    }

    /// Hint the final output and the CPU budget left after reserving asset workers.
    /// A later change to the output or shader options discards the speculative work.
    pub fn prepare_pipelines(&mut self, lean: bool, windowed: bool, spare: usize) {
        if self.preparation.is_none() && !self.aborted {
            let variant = self.variant(lean, windowed);
            self.preparation = Preparation::start(&self.inner.platform, variant, spare);
        }
    }

    /// Restore deterministic descriptor slots after out-of-order transfers.
    pub fn order_materials_by_key(&mut self) {
        self.inner.resources.assets.order_by_key();
    }

    pub fn material(&mut self, input: Material<'_>) -> Result<()> {
        ensure!(!self.aborted, "Discard the failed forest upload");
        // A later texture may fail after copies for earlier planes were
        // recorded. Those temporary destinations will no longer be alive.
        self.aborted = true;
        let size = input.maps.iter().map(|m| m.len()).sum::<usize>();
        let state = &mut self.inner;
        let resources = &mut *state.resources;
        resources.assets.material(
            &state.platform.device,
            state.queue.active()?,
            input,
            &mut resources.staging,
        )?;
        self.bytes += size;
        // Retire complete materials often enough to reuse the common staging
        // sizes. A single material can exceed this submission threshold.
        if self.bytes >= 16 << 20 {
            self.flush()?;
            self.inner.queue.start()?;
        }
        self.aborted = false;
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        let state = &mut self.inner;
        let i = state.queue.index();
        state.queue.submit()?;
        state
            .queue
            .retire(&state.platform, i)?
            .context("Missing forest upload fence")?;
        state.resources.staging.retire();
        self.bytes = 0;
        Ok(())
    }

    pub fn offscreen(
        self,
        size: [u32; 2],
        lean: bool,
        sky: Image<'_>,
        ambient: Image<'_>,
    ) -> Result<Creek> {
        self.finish(None, size, lean, sky, ambient)
    }

    pub fn window(
        self,
        window: impl HasWindowHandle + 'static,
        size: [u32; 2],
        lean: bool,
        sky: Image<'_>,
        ambient: Image<'_>,
    ) -> Result<Creek> {
        self.finish(Some(Box::new(window)), size, lean, sky, ambient)
    }

    fn finish(
        mut self,
        window: Option<Box<dyn HasWindowHandle>>,
        size: [u32; 2],
        lean: bool,
        sky: Image<'_>,
        ambient: Image<'_>,
    ) -> Result<Creek> {
        ensure!(!self.aborted, "Discard the failed forest upload");
        let state = &mut self.inner;
        state.resources.assets.environment(
            &state.platform.device,
            state.queue.active()?,
            sky,
            ambient,
        )?;
        self.flush()?;
        let platform = self.inner.platform.clone();
        let device = &platform.device;
        let variant = self.variant(lean, window.is_some());
        let (queue, assets, staging) = {
            let (queue, upload) = self.inner.into_render_queue()?;
            (queue, upload.assets, upload.staging.stats)
        };
        let surface = window
            .map(|w| Surface::new(&platform, &queue, w, size))
            .transpose()?;
        let start = Instant::now();
        let Ready {
            programs,
            accumulate,
            report: pipeline_cache,
            launch_us,
            build_us,
            join_us,
        } = Preparation::finish(self.preparation.take(), &platform, variant)?;
        let commands = self
            .use_indirect
            .then(|| draw::Indirect::new(device))
            .transpose()?;
        let pipeline_us = launch_us + start.elapsed().as_micros() as u64;
        let slots = (0..IN_FLIGHT)
            .map(|_| SlotData::new(device))
            .collect::<Result<Vec<_>>>()?;
        let targets = Targets::new(device, size, lean, surface.is_none(), self.temporal)?;
        let tables = Tables::new(device, &assets, &slots, &targets)?;
        let resources = State {
            material_flags: assets.upload_flags(device)?,
            assets,
            programs,
            accumulate,
            history: Default::default(),
            surface,
            lean,
            targets,
            tables,
            slots,
            pipeline_us,
            pipeline_build_us: build_us,
            pipeline_join_us: join_us,
            pipeline_cache,
            staging,
            pages: Pages::new(&platform, lean, self.streaming)?,
            packets: Default::default(),
            commands,
            probe: None,
            trace_next: false,
            trace_exit: None,
            rows: [None; IN_FLIGHT],
            pending: vec![],
            readbacks: std::array::from_fn(|_| None),
        };
        ensure!(
            platform.check_messages()? == 0,
            "D3D12 setup validation warnings"
        );
        Ok(Creek(Lifetime {
            platform,
            queue: ManuallyDrop::new(queue),
            resources: ManuallyDrop::new(resources),
        }))
    }
}

struct State {
    assets: Assets,
    material_flags: ID3D12Resource,
    programs: Vec<Pipeline>,
    accumulate: Option<Pipeline>,
    history: history::History,
    surface: Option<Surface<'static>>,
    targets: Targets,
    tables: Tables,
    lean: bool,
    pipeline_us: u64,
    pipeline_build_us: u64,
    pipeline_join_us: Option<u64>,
    pipeline_cache: library::Report,
    staging: transfer::StagingStats,
    pages: Pages,
    packets: [draw::Packets; 5],
    commands: Option<draw::Indirect>,
    probe: Option<draw::Probe>,
    trace_next: bool,
    trace_exit: Option<audit::Exit>,
    slots: Vec<SlotData>,
    rows: [Option<usize>; IN_FLIGHT],
    pending: Vec<MeasuredFrame>,
    readbacks: [Option<transfer::Readback>; IN_FLIGHT],
}

pub struct Creek(Lifetime<State>);

impl Creek {
    fn history_bytes(&self) -> u64 {
        let s = &*self.0.resources;
        if s.accumulate.is_none() {
            return 0;
        }
        u64::from(s.targets.size[0]) * u64::from(s.targets.size[1]) * 32 + 32768
    }

    pub fn info(&self) -> Result<Value> {
        let s = &*self.0.resources;
        Ok(json!({
            "adapter":self.0.platform.describe()?,
            "frequency_hz":self.0.queue.frequency,"frames_in_flight":IN_FLIGHT,
            "pipeline_cache":s.pipeline_cache.info(),
            "pipeline_build_us":s.pipeline_build_us,
            "pipeline_join_us":s.pipeline_join_us,
            "material_placement":{
                "heaps":s.assets.placement.heaps,
                "textures":s.assets.placement.textures,
                "heap_bytes":s.assets.placement.bytes,
                "committed":s.staging.copies - s.assets.placement.textures,
            },
            "material_staging":{
                "copies":s.staging.copies,
                "reused":s.staging.reused,
                "peak_retained_bytes":s.staging.peak_retained_bytes,
            },
            "pipeline_us":s.pipeline_us, "pipelines":s.programs.len()+usize::from(s.accumulate.is_some())
                +usize::from(s.programs[Pass::Embers as usize].remaining_samples.is_some()),
            "mesh_upload_arena_bytes":s.pages.arena_bytes(),
            "mesh_default_reserve_bytes":s.pages.default_bytes(),
            "history_bytes":self.history_bytes(),
            "output": if s.surface.is_some() { "Bgra8UnormSrgb" } else { "Rgba8UnormSrgb" },
        }))
    }
    pub fn stats(&self) -> Value {
        let mut stats = self.0.resources.pages.stats();
        let assets = &self.0.resources.assets;
        stats["image_bytes"] = json!(assets.bytes);
        stats["image_upload_bytes"] = json!(assets.bytes - assets.normal_bytes_saved);
        stats["flat_normal_maps"] = json!(assets.flat_maps);
        if self.0.resources.accumulate.is_some() {
            stats["previous_camera_accepted"] = json!(self.0.resources.history.accepted);
            stats["history_bytes"] = json!(self.history_bytes());
        }
        if let Some(commands) = &self.0.resources.commands {
            stats["indirect"] = commands.stats();
        }
        stats
    }
    pub fn reset_history(&mut self) {
        self.0.resources.history.reset();
    }
    pub fn size(&self) -> [u32; 2] {
        self.0.resources.targets.size
    }
    pub fn needs_lights(&self) -> bool {
        !self.0.resources.targets.lights_ready
    }
    pub fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        self.drain()?;
        let Lifetime {
            platform,
            queue,
            resources,
        } = &mut self.0;
        let s = &mut **resources;
        let surface = s
            .surface
            .as_mut()
            .context("Cannot resize an offscreen capture")?;
        surface.resize(platform, queue, size)?;
        s.history.reset();
        if !size.contains(&0) && size != s.targets.size {
            let targets = Targets::new(
                &platform.device,
                size,
                s.lean,
                false,
                s.accumulate.is_some(),
            )?;
            s.history.next = 0;
            let tables = Tables::new(&platform.device, &s.assets, &s.slots, &targets)?;
            s.tables = tables;
            s.targets = targets;
            s.trace_exit = None;
        }
        Ok(())
    }
    pub fn available(&self) -> Result<bool> {
        let s = &*self.0.resources;
        if let Some(surface) = &s.surface {
            ensure!(
                surface.size == s.targets.size,
                "Surface and renderer extent disagree"
            );
            return Ok(surface.current()?.is_some());
        }
        Ok(true)
    }
    fn retire(&mut self, i: usize) -> Result<()> {
        self.retire_with_cpu(i, None).map(|_| ())
    }

    fn retire_with_cpu(&mut self, i: usize, cpu: Option<&mut RetireCpu>) -> Result<bool> {
        let Lifetime {
            platform,
            queue,
            resources,
        } = &mut self.0;
        if let Some((_, times)) = queue.retire_with_cpu(platform, i, cpu)? {
            if let Some(row) = resources.rows[i].take() {
                resources
                    .pending
                    .push(MeasuredFrame::from_intervals(row, &times)?);
            }
            if platform.validation != crate::Validation::Off {
                ensure!(platform.check_messages()? == 0, "D3D12 validation warnings");
            }
            return Ok(true);
        }
        Ok(false)
    }
    pub fn ready(&mut self) -> Result<()> {
        self.retire(self.0.queue.index())
    }
    pub fn ready_measured(&mut self) -> Result<Option<RetireCpu>> {
        let mut cpu = RetireCpu::default();
        Ok(self
            .retire_with_cpu(self.0.queue.index(), Some(&mut cpu))?
            .then_some(cpu))
    }
    pub fn drain(&mut self) -> Result<()> {
        for i in 0..IN_FLIGHT {
            self.retire(i)?;
        }
        self.0.platform.healthy()
    }
    pub fn timings(&mut self) -> impl Iterator<Item = MeasuredFrame> + '_ {
        self.0.resources.pending.drain(..)
    }

    /// Include the observed command graph in the next recorded submission.
    pub fn trace_next_frame(&mut self) {
        self.0.resources.trace_next = true;
    }

    pub fn render(&mut self, frame: &Frame<'_>, options: RenderOptions) -> Result<Submission> {
        self.ready()?;
        ensure!(self.available()?, "Surface suspended");
        let Lifetime {
            platform,
            queue,
            resources,
        } = &mut self.0;
        let s = &mut **resources;
        ensure!(
            !options.capture || s.surface.is_none(),
            "Capture requires an offscreen texture"
        );
        ensure!(s.pending.len() < 4096, "Drain pending GPU timestamps");
        ensure!(s.probe.is_none(), "Unretired draw queries");
        if s.commands.is_some() {
            let graph = std::mem::take(&mut s.trace_next);
            ensure!(
                !options.measure_draws && !graph,
                "Command graph and per-draw counters require direct draws"
            );
        }
        if options.measure_draws {
            ensure!(
                options.wait && s.surface.is_none() && s.targets.lights_ready,
                "Draw statistics require a warmed, synchronous offscreen render"
            );
            s.probe = Some(draw::Probe::new(&platform.device, frame)?);
        }
        let i = queue.index();
        let slot = queue.start()?;
        let prior = s.trace_exit.take();
        let trace = std::mem::take(&mut s.trace_next)
            .then(|| trace::Trace::new(&s.targets, frame, i, s.history.next, prior));
        let readback = draw::record(s, &platform.device, slot, i, frame, options, trace.as_ref())?;
        // A failed wait can leave this copy in flight while another slot starts.
        s.readbacks[i] = readback;
        s.rows[i] = options.timestamp_row;
        let page_work = s.pages.work;
        let encoded = Instant::now();
        let (submitted, presentation, presented) = queue.execute(|| {
            let submitted = Instant::now();
            let status = s.surface.as_ref().map(Surface::present).transpose()?;
            Ok((submitted, status, Instant::now()))
        })?;
        let mut retire_after = None;
        let pixels = if options.capture || options.wait {
            if options.measure_stream {
                let mut cpu = RetireCpu::default();
                retire_after = self.retire_with_cpu(i, Some(&mut cpu))?.then_some(cpu);
            } else {
                self.retire(i)?;
            }
            if let Some(readback) = self.0.resources.readbacks[i].take() {
                // SAFETY: This frame's fence covers the readback copy.
                Some(unsafe { readback.packed()? })
            } else {
                None
            }
        } else {
            None
        };
        let indexed = if let Some(probe) = self.0.resources.probe.take() {
            // SAFETY: Draw queries always require wait above. retire(i) returned
            // only after the direct queue fence for this command list completed.
            unsafe { probe.read(frame, self.0.queue.frequency)? }
        } else {
            Vec::new()
        };
        Ok(Submission {
            indexed,
            graph: trace.map(|trace| trace.report(&mut self.0.resources.trace_exit)),
            encoded,
            submitted,
            presented,
            presentation,
            pixels,
            page_work,
            retire_after,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn scene_camera() -> Vec<u8> {
        let mut camera = [[0f32; 4]; 27];
        camera[0] = [0., 3., 0., 1.];
        camera[1][0] = 1.;
        camera[2][1] = 1.;
        camera[3][2] = 1.;
        camera[5] = [0.8, 0., -0.6, 2.];
        camera[6] = [1., 1., 0.1, 100.];
        camera[8] = [1., 0., 1., 0.];
        camera[12][1] = 1.;
        camera[26][2] = 1.;
        camera
            .into_iter()
            .flatten()
            .flat_map(f32::to_le_bytes)
            .collect()
    }

    pub(super) fn offscreen(upload: Upload) -> Result<Creek> {
        let image = || Image {
            size: [1, 1],
            mips: 1,
            data: &[255; 4],
        };
        upload.offscreen(
            [32, 32],
            true,
            Image {
                data: &[0; 4],
                ..image()
            },
            image(),
        )
    }

    #[test]
    fn transfer_intervals_are_separate_from_the_render_total() -> Result<()> {
        let row = MeasuredFrame::from_intervals(7, &[101, 102, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10])?;
        assert_eq!((row.row, row.wind_ns, row.pages_ns), (7, 101, 102));
        assert_eq!(row.passes_ns, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 55]);
        assert!(MeasuredFrame::from_intervals(0, &[1; 10]).is_err());
        assert_eq!(row.history_ns, None);
        let h = MeasuredFrame::from_intervals(9, &[101, 102, 1, 2, 3, 4, 5, 6, 7, 8, 33, 9, 10])?;
        assert_eq!(h.history_ns, Some(33));
        assert_eq!(h.passes_ns, [1, 2, 3, 4, 5, 6, 7, 8, 42, 10, 88]);
        assert!(MeasuredFrame::from_intervals(0, &[1; 14]).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "run with Windows Graphics Tools on the software adapter"]
    fn batch_slices_keep_distinct_addresses_checks_and_lifetimes() -> Result<()> {
        let mut pages = Pages::default();
        let mut upload = Upload::new(Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        })?;
        let d = &upload.inner.platform.device;
        let slot = upload.inner.queue.active()?;
        let a = Arc::new(vec![0; 120]);
        let mut b = vec![0; 156];
        b[144] = 3;
        let b = Arc::new(b);
        let draws = [
            MeshDraw {
                key: 5,
                page: &a,
                material: "a",
                vertices: 0..108,
                indices: 108..120,
                instances: 0..1,
            },
            MeshDraw {
                key: 6,
                page: &b,
                material: "b",
                vertices: 0..144,
                indices: 144..156,
                instances: 0..1,
            },
        ];
        let frame = Frame {
            instances: &[],
            draws: [&draws; 5],
            resident: &[5, 6],
            cameras: &[],
            wind: None,
            jobs: &[],
            sprites: 0,
            draw_particles: false,
            reflect: false,
            bounce_passes: None,
            scatter: false,
            optical: false,
        };
        pages.begin(slot, frame.resident);
        pages.start_pages(d, slot, &frame)?;
        assert_eq!((pages.work.pages, pages.work.bytes), (2, 276));
        let base = pages.get(d, slot, &draws[0])?;
        assert_eq!(pages.get(d, slot, &draws[1])?, base + 120);
        let short = MeshDraw {
            key: 6,
            page: &b,
            material: "b",
            vertices: 36..144,
            indices: 144..156,
            instances: 0..1,
        };
        assert!(pages.get(d, slot, &short).is_err());
        let mut offset = MeshDraw {
            key: 6,
            page: &b,
            material: "b",
            vertices: 0..108,
            indices: 120..132,
            instances: 0..1,
        };
        assert_eq!(pages.get(d, slot, &offset)?, base + 120);
        for invalid in [108..118, 96..108, 109..121, 144..156, 148..160] {
            offset.indices = invalid;
            assert!(pages.get(d, slot, &offset).is_err());
        }
        pages.begin(slot, &[6]);
        assert_eq!(pages.stats()["retained_batch_bytes"], 120);
        assert!(pages.get(d, slot, &draws[0]).is_err());
        assert_eq!(pages.get(d, slot, &draws[1])?, base + 120);
        pages.begin(slot, &[]);
        assert_eq!(pages.stats()["retained_batch_bytes"], 0);
        pages.begin(slot, frame.resident);
        pages.start_pages(d, slot, &frame)?;
        assert_eq!(pages.work.bytes, 0);
        pages.get(d, slot, &draws[0])?;
        assert_eq!(pages.work.bytes, 120);
        pages.begin(slot, &[]);
        upload.flush()
    }

    #[test]
    #[ignore = "run with Windows Graphics Tools on the software adapter"]
    fn a_partial_material_upload_cannot_be_submitted() -> Result<()> {
        let mut upload = Upload::new(Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        })?;
        let block = [0; 16];
        let material = |normal| Material {
            key: "edge",
            side: 4,
            mips: 1,
            layers: 1,
            maps: [&block, normal, &block],
            flags: [0; 16],
        };
        assert!(upload.material(material(&[])).is_err());
        let e = upload.material(material(&block)).unwrap_err();
        assert!(e.to_string().contains("Discard the failed forest upload"));
        let image = || Image {
            size: [1, 1],
            mips: 1,
            data: &[0; 4],
        };
        let finish = upload.offscreen([64, 64], false, image(), image());
        assert!(
            matches!(finish, Err(e) if e.to_string().contains("Discard the failed forest upload"))
        );
        Ok(())
    }
}
