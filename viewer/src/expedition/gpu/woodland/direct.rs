//! Bind the shared camera, paging, weather and effect plans to the direct renderer.
use super::{Frame, Site, Views, maps, shader_sources, stream, views};
use crate::{
    capture,
    gpu::timing::{self, Omit},
    lighting::{self, Bounce, Post, Reflections},
    mesh::Mesh,
    particles,
    shell::Playback,
    wind,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{cell::RefCell, sync::Arc, time::Instant};
use taktvale_d3d12::{
    Validation,
    forest::{self, RenderOptions},
};
use winit::window::Window;

mod startup;
mod telemetry;
mod workload;

pub(crate) struct Device {
    run: RefCell<Run>,
    settings: views::Settings,
    size: [u32; 2],
    info: Value,
    renderer: Value,
    window: bool,
    texture_bytes: u64,
}

struct Run {
    site: Arc<Site>,
    backend: forest::Creek,
    stream: stream::Native,
    wind: wind::Volume,
    uploads: u64,
    prepare_ns: u64,
    particles: particles::Batch,
}

fn image(src: &maps::Image) -> forest::Image<'_> {
    forest::Image {
        size: src.size,
        mips: src.mips,
        data: &src.data,
    }
}

impl Device {
    pub fn new(
        window: Option<Arc<Window>>,
        size: [u32; 2],
        mesh: &Mesh,
        validation: Validation,
    ) -> Result<Self> {
        let site = mesh.creek.as_ref().context("Missing forest site")?.clone();
        let shader = forest::shader_identity()?;
        ensure!(
            shader["combined_source"]["sha256"]
                == capture::digest(shader_sources::SOURCE.as_bytes()),
            "Native and reference shader sources differ"
        );
        let look = lighting::get();
        let live = window.is_some();
        let threads = forest::startup_parallelism();
        let eye = mesh.creek_initial_eye;
        let ready = startup::run(
            startup::Task::Stream,
            threads.saturating_sub(1),
            || {
                let start = Instant::now();
                let mut stream = stream::Native::new(look.lean, &site)?;
                let prepared = Instant::now();
                let detail = stream.preload(&site, eye)?;
                Ok((
                    stream,
                    detail,
                    prepared.duration_since(start),
                    prepared.elapsed(),
                ))
            },
            |workers| Self::upload(window, size, mesh, validation, &site, look.lean, workers),
        )?;
        let (stream, detail, build, prefetch) = ready.prepared;
        let (backend, mut info, texture_bytes) = ready.owner;
        info["stream_load"] = json!({
            "parallel":ready.parallel, "wait_ns":ready.wait_ns,
            "build_ns":build.as_nanos(), "prefetch_ns":prefetch.as_nanos(), "detail":detail,
        });
        let a = &info["adapter"];
        ensure!(
            a["name"].is_string() && a["backend"] == "D3D12" && a["software"] == false,
            "Expected a hardware Direct3D 12 device"
        );
        let adapter = json!({"name":a["name"],"vendor":a["vendor"],"device":a["device"],"luid":a["luid"],
            "backend":"D3D12","driver_info":a["driver_version"],"validation":a["validation"]});
        let mut renderer = json!({
            "implementation":"taktvale-d3d12", "adapter":adapter,"scene_msaa":4,
            "target":{"kind":if live{"surface"}else{"offscreen"},"format":info["output"],"srgb":true,"sample_count":1},
            "compiler":{"name":"offline-dxc","shader_model":"6_0","output":"DXIL",
                "toolchain":shader["toolchain"],"artifact":shader["artifact_identity"]},
        });
        if mesh.creek_indirect {
            renderer["draws"] = json!("indirect-v1");
        }
        if mesh.creek_split_particles {
            renderer["particle_blend"] = json!("split-4x-v1");
        }
        if mesh.creek_temporal {
            renderer["temporal"] = json!("wind-v1");
        }
        let settings = views::Settings {
            look,
            levels: look.levels(),
            bounce: look.bounce(),
            passes: look.passes(),
            post: look.finish(),
            reflections: look.specular(),
            wind_history: mesh.creek_temporal,
        };
        let run = RefCell::new(Run {
            backend,
            stream,
            site,
            wind: Default::default(),
            uploads: 0,
            prepare_ns: 0,
            particles: Default::default(),
        });
        Ok(Self {
            run,
            settings,
            size,
            info,
            renderer,
            window: live,
            texture_bytes,
        })
    }

    fn upload(
        window: Option<Arc<Window>>,
        size: [u32; 2],
        mesh: &Mesh,
        validation: Validation,
        site: &Site,
        lean: bool,
        workers: usize,
    ) -> Result<(forest::Creek, Value, u64)> {
        let start = Instant::now();
        let mut texture_bytes = 0;
        let mut device_ns = 0;
        let mut device_worker_ns = None;
        let mut pipeline_start_ns = 0;
        let mut material_submit_ns = 0;
        let ready = startup::run(
            startup::Task::Environment,
            workers,
            || Ok((maps::sky_data(site)?, maps::ambient_data(site))),
            |available| {
                let open = |spare| {
                    let device = Instant::now();
                    let (mut upload, elapsed) =
                        forest::DeviceStart::upload(mesh.creek_device.as_deref(), validation)?;
                    device_worker_ns = elapsed.map(|t| t.as_nanos());
                    device_ns = device.elapsed().as_nanos();
                    upload.enable_history(mesh.creek_temporal);
                    upload.split_particle_samples(mesh.creek_split_particles);
                    let launch = Instant::now();
                    upload.prepare_pipelines(lean, window.is_some(), spare);
                    pipeline_start_ns = launch.elapsed().as_nanos();
                    Ok(upload)
                };
                maps::materials(&site.pack, lean, available, open, |upload, m| {
                    texture_bytes += m.planes.iter().map(|p| p.len() as u64).sum::<u64>();
                    let submit = Instant::now();
                    upload
                        .material(forest::Material {
                            key: m.key,
                            side: m.side,
                            mips: m.mips,
                            layers: m.layers,
                            maps: m.planes,
                            flags: m.flags,
                        })
                        .with_context(|| format!("Uploading {}", m.key))?;
                    material_submit_ns += submit.elapsed().as_nanos();
                    Ok(())
                })
            },
        )?;
        let material_ns =
            start.elapsed().as_nanos() - device_ns - pipeline_start_ns - ready.wait_ns;
        let (mut upload, loading) = ready.owner;
        let (sky, ambient) = ready.prepared;
        if loading.early_ground {
            upload.order_materials_by_key();
        }
        upload.enable_indirect(mesh.creek_indirect);
        // Lean reduced transfer time but regressed at the frame tail in the paired walks.
        upload.reserve_streaming_meshes(mesh.creek_streaming && !lean);
        texture_bytes += sky.data.len() as u64;
        let backend = if let Some(w) = window {
            upload.window(w, size, lean, image(&sky), image(&ambient))?
        } else {
            upload.offscreen(size, lean, image(&sky), image(&ambient))?
        };
        let mut info = backend.info()?;
        info["material_load"] = json!({
            "workers":loading.workers,
            "placement":info["material_placement"],
            "read_prepare_upload_ns":material_ns,
            "submit_ns":material_submit_ns,
            "pipeline_owner_us":info["pipeline_us"],
            "pipeline_build_us":info["pipeline_build_us"],
            "pipeline_join_us":info["pipeline_join_us"],
            "peak_reserved_bytes":loading.peak,
            "reused_archive_bytes":loading.reused_archive_bytes,
            "early_ground":loading.early_ground,
            "device_open_ns":device_ns,
            "device_worker_ns":device_worker_ns,
            "environment_parallel":ready.parallel,
            "environment_wait_ns":ready.wait_ns,
        });
        Ok((backend, info, texture_bytes))
    }

    pub fn reset_history(&self) {
        self.run.borrow_mut().backend.reset_history();
    }
    pub fn name(&self) -> &str {
        self.info["adapter"]["name"].as_str().unwrap()
    }
    pub fn material_load(&self) -> &Value {
        &self.info["material_load"]
    }
    pub fn comparison(&self) -> Value {
        self.renderer.clone()
    }
    pub fn aspect(&self) -> f32 {
        self.size[0] as f32 / self.size[1] as f32
    }
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let size = [width, height];
        self.run.get_mut().backend.resize(size)?;
        if width > 0 && height > 0 {
            self.size = size;
        }
        Ok(())
    }

    pub fn cycle_levels(&mut self) -> String {
        let available = self.settings.look.levels();
        if available == 0 {
            return String::from("Launch with --gi on to inspect the grids");
        }
        self.settings.levels = self.settings.levels % available + 1;
        if self.settings.bounce == Bounce::Off {
            self.settings.bounce = Bounce::On;
        }
        format!(
            "Ground bounce radii {} / {}",
            self.settings.levels, available
        )
    }

    pub fn cycle_reflections(&mut self) -> String {
        if self.settings.look.bounce() == Bounce::Off {
            return String::from("Launch with --gi on to inspect reflections");
        }
        if self.settings.bounce != Bounce::On {
            self.settings.bounce = Bounce::On;
            self.settings.reflections = Reflections::On;
        } else {
            self.settings.reflections = self.settings.reflections.next();
        }
        format!("Reflections {}", self.settings.reflections.name())
    }
    pub fn cycle_post(&mut self) -> String {
        self.settings.post = self.settings.post.next();
        if self.settings.reflections == Reflections::Only {
            self.settings.reflections = Reflections::On;
        }
        format!("Post {}", self.settings.post.name())
    }
    pub fn cycle_bounces(&mut self) -> String {
        if self.settings.passes == 0 {
            return String::from("Launch with --gi on to inspect the bounce");
        }
        self.settings.passes = 3 - self.settings.passes;
        if self.settings.bounce == Bounce::Off {
            self.settings.bounce = Bounce::On;
        }
        format!("Diffuse bounces {}", self.settings.passes)
    }
    pub(crate) fn set_light(&mut self, light: u8) {
        self.settings.look.light = light;
    }
    pub fn cycle_light(&mut self, indirect: bool) -> String {
        if indirect {
            if self.settings.look.bounce() == Bounce::Off {
                return String::from("Launch with --gi on to inspect the bounce");
            }
            self.settings.bounce = self.settings.bounce.next();
            if self.settings.reflections == Reflections::Only {
                self.settings.reflections = Reflections::On;
            }
        } else {
            self.settings.look.light = (self.settings.look.light + 1) % 3;
        }
        format!(
            "{} / GI {:?}",
            ["Day", "Dusk", "Night"][self.settings.look.light as usize],
            self.settings.bounce
        )
    }

    pub fn page_stats(&self) -> Value {
        let r = self.run.borrow();
        let mut wind = r.wind.record();
        wind["uploads"] = json!(r.uploads);
        let side = if self.settings.look.lean { 128 } else { 256 };
        let cache = &self.info["pipeline_cache"];
        json!({"shader_parts":shader_sources::PARTS.len(), "stream":r.stream.profile(),"wind":wind,
           "pipeline_cache":{"source":cache["source"],"hits":cache["hits"],"threads":cache["threads"],
             "pipelines":self.info["pipelines"]},
           "particles":r.particles.stats(), "texture_bytes":self.texture_bytes,"shadow_side":side*8,
           "bounce_maps_bytes":side*side*8*3, "placements":r.site.count(),"direct":r.backend.stats()})
    }
    pub fn render_and_wait(&self, frame: &Frame<'_>) -> Result<()> {
        self.run.borrow_mut().draw(
            &self.settings,
            frame,
            false,
            None,
            RenderOptions {
                wait: true,
                ..Default::default()
            },
        )?;
        Ok(())
    }
    pub fn present_with_detail(&self, frame: &Frame<'_>, settle: bool) -> Result<bool> {
        let mut r = self.run.borrow_mut();
        if !r.backend.available()? {
            return Ok(false);
        }
        r.draw(
            &self.settings,
            frame,
            settle,
            None,
            RenderOptions::default(),
        )?;
        Ok(true)
    }
    pub(crate) fn graph(
        &self,
        prior: Option<&Frame<'_>>,
        subject: &Frame<'_>,
        omit: Option<Omit>,
    ) -> Result<(Value, Option<Vec<u8>>)> {
        let mut run = self.run.borrow_mut();
        if let Some(frame) = prior {
            run.backend.trace_next_frame();
            let warmup = run.draw(
                &self.settings,
                frame,
                true,
                omit,
                RenderOptions {
                    wait: true,
                    ..Default::default()
                },
            )?;
            let mut audit = warmup.graph.context("Missing warmup graph")?;
            if audit["valid"] == true && audit["barriers"]["seed"] != "creation" {
                audit["valid"] = json!(false);
                audit["error"] = json!("Warmup must begin with newly created targets");
            }
            if audit["valid"] != true {
                audit["phase"] = json!("warmup");
                return Ok((audit, None));
            }
        }
        run.backend.trace_next_frame();
        let frame = run.draw(
            &self.settings,
            subject,
            true,
            omit,
            RenderOptions {
                capture: true,
                ..Default::default()
            },
        )?;
        let mut graph = frame.graph.context("Missing D3D12 command graph")?;
        let expected = if prior.is_some() {
            "previous_submission"
        } else {
            "creation"
        };
        if graph["valid"] == true && graph["barriers"]["seed"] != expected {
            graph["valid"] = json!(false);
            graph["error"] = json!(format!("Expected {expected} target states"));
        }
        let pixels = frame.pixels.context("Missing D3D12 readback")?;
        Ok((graph, Some(pixels)))
    }

    pub fn pixels(&self, frame: &Frame<'_>) -> Result<Vec<u8>> {
        self.run
            .borrow_mut()
            .draw(
                &self.settings,
                frame,
                true,
                None,
                RenderOptions {
                    capture: true,
                    ..Default::default()
                },
            )?
            .pixels
            .context("Missing D3D12 readback")
    }
}

impl Run {
    fn draw(
        &mut self,
        settings: &views::Settings,
        frame: &Frame<'_>,
        settle: bool,
        omit: Option<Omit>,
        options: RenderOptions,
    ) -> Result<forest::Submission> {
        let views = Views::new(
            settings,
            &self.site,
            frame,
            if settings.look.lean { 1024 } else { 2048 },
        );
        let reflect = settings.bounce == Bounce::On
            && settings.reflections != Reflections::Off
            && settings.look.planar != Some(false)
            && self.stream.water_visible(&views, self.backend.size()[1]);
        let stream_start = options.measure_stream.then(Instant::now);
        self.stream.prepare(&self.site, &views, reflect, settle)?;
        if let Some(t) = stream_start {
            self.prepare_ns = t.elapsed().as_nanos() as u64;
        }
        let first = self.backend.needs_lights();
        let wind_changed = self.wind.refresh(
            settings.look.wind,
            frame.seconds,
            frame.focus,
            &frame.moving.gusts,
        );
        let wind = (wind_changed || first).then_some(self.wind.data.as_flattened());
        if wind.is_some() {
            self.uploads += 1;
        }
        self.particles
            .prepare(particles::get(), &frame.moving.sources, Some(frame.lens));
        let cameras: Vec<_> = (0..if first { 16 } else { 4 })
            .map(|i| views.bytes(settings, &self.site, frame, i, reflect, omit))
            .collect();
        let skip = match omit {
            Some(Omit::NearCasters) => Some(stream::NEAR),
            Some(Omit::FarCasters) => Some(stream::FAR),
            _ => None,
        };
        if let Some(i) = skip {
            self.stream.skip(i);
        }
        let mut draws: [Vec<forest::MeshDraw<'_>>; 5] = Default::default();
        for (i, list) in draws.iter_mut().enumerate() {
            if skip == Some(i) || (i == stream::MIRROR && !reflect) || (i == 4 && !first) {
                continue;
            }
            self.stream.visit(i, |m: stream::NativeDraw<'_>| {
                ensure!(
                    m.indices.end - m.indices.start == u64::from(m.index_count) * 4,
                    "Mismatched packed indices"
                );
                list.push(forest::MeshDraw {
                    key: m.key,
                    page: m.page,
                    material: m.material,
                    indices: m.indices,
                    vertices: m.vertices,
                    instances: m.instances,
                });
                Ok(())
            })?;
        }
        let world = settings.bounce != Bounce::Only && settings.reflections != Reflections::Only;
        let resident: Vec<_> = self.stream.resident_keys().collect();
        let input = forest::Frame {
            instances: self.stream.instances(),
            draws: draws.each_ref().map(Vec::as_slice),
            resident: &resident,
            cameras: &cameras,
            wind,
            jobs: &self.particles.bytes,
            sprites: self.particles.slots,
            draw_particles: world,
            reflect,
            bounce_passes: (settings.bounce != Bounce::Off).then_some(settings.passes),
            scatter: world && settings.post != Post::Off,
            optical: views::optical(settings, frame),
        };
        self.backend.render(&input, options)
    }
}

pub(crate) struct Profile {
    request: timing::Request,
    path: timing::Path,
    trace: timing::Trace,
    streaming: telemetry::Stream,
}
impl Profile {
    pub fn new(request: timing::Request, path: timing::Path) -> Self {
        Self {
            request,
            path,
            trace: timing::Trace::new(request, path),
            streaming: telemetry::Stream::new(request),
        }
    }
    pub fn done(&self) -> bool {
        self.trace.done()
    }
    fn collect(&mut self, run: &mut Run) -> Result<()> {
        for frame in run.backend.timings() {
            self.trace.set_gpu(frame.row, frame.passes_ns)?;
            self.streaming.retire(frame)?;
        }
        Ok(())
    }
    pub fn draw(
        &mut self,
        device: &Device,
        frame: &Frame<'_>,
        tick: u32,
        start: Instant,
        playback: Option<Playback>,
    ) -> Result<bool> {
        let prepared = Instant::now();
        ensure!(
            !self.done() && (self.path == timing::Path::Window) == device.window,
            "Unexpected direct frame"
        );
        let mut run = device.run.borrow_mut();
        let row = self.trace.len();
        let retire_before = run.backend.ready_measured()?;
        let ready = Instant::now();
        if !run.backend.available()? {
            self.trace.miss();
            return Ok(false);
        }
        let acquired = Instant::now();
        let wait = row == 0 || self.path == timing::Path::Serial;
        let options = RenderOptions {
            timestamp_row: self.request.timestamps.then_some(row),
            measure_stream: true,
            measure_draws: false,
            wait,
            capture: false,
        };
        let wind_before = run.uploads;
        let submission = run.draw(
            &device.settings,
            frame,
            playback.is_some_and(|p| p.paused),
            self.request.omit,
            options,
        )?;
        let end = Instant::now();
        let s = device.settings;
        let timings = timing::Instants {
            start,
            prepared,
            ready,
            acquired,
            encoded: submission.encoded,
            submitted: submission.submitted,
            presented: submission.presented,
            end,
            wait,
            needs_slot: row > taktvale_d3d12::IN_FLIGHT && self.path != timing::Path::Serial,
        };
        self.streaming.push(
            tick,
            &run,
            submission.page_work,
            [retire_before, submission.retire_after],
            wind_before != run.uploads,
            &timings,
        );
        self.trace.push(
            timing::FrameSample {
                tick,
                frame,
                playback,
                size: device.size,
                triangles: run.stream.triangles(),
                settings: timing::Settings {
                    light: s.look.light,
                    bounce: s.bounce,
                    passes: s.passes,
                    levels: s.levels,
                    reflections: s.reflections,
                    post: s.post,
                },
            },
            timings,
            || run.stream.profile(),
        )?;
        self.collect(&mut run)?;
        Ok(true)
    }
    pub fn finish(mut self, device: &Device) -> Result<Value> {
        let mut run = device.run.borrow_mut();
        let drain_start = Instant::now();
        run.backend.drain()?;
        let end = Instant::now();
        self.collect(&mut run)?;
        let timestamps = if self.request.timestamps {
            let frequency = device.info["frequency_hz"]
                .as_f64()
                .context("Missing D3D12 timestamp frequency")?;
            timing::TimestampStatus::Available {
                period_ns: 1e9 / frequency,
            }
        } else {
            timing::TimestampStatus::Disabled
        };
        let mut report = self.trace.finish(timing::Report {
            drain_start,
            end,
            adapter: device.renderer["adapter"].clone(),
            renderer: device.comparison(),
            present_mode: device.window.then(|| "DXGI sync interval 1".into()),
            timestamps,
        })?;
        report["direct"] =
            json!({"setup":device.info,"end":run.backend.info()?,"meshes":run.backend.stats()});
        report["direct"]["streaming"] = self.streaming.finish()?;
        Ok(report)
    }
}
