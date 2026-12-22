//! Optional observation of the forest recorder. Resource keys are logical names, not GPU handles.
use super::{
    audit::{Audit, Exit},
    graph::*,
    tables::{Handle, Source},
    *,
};
use std::{cell::RefCell, collections::BTreeMap};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Key {
    Srv(Source),
    Msaa,
    ReflectionDepth,
    Offscreen,
    BackBuffer,
    Camera,
    Instances,
    WindUpload,
    Readback,
    Page(u64),
    PageUpload(u64),
    MaterialFlags(u8),
}

impl From<Source> for Key {
    fn from(source: Source) -> Self {
        Self::Srv(source)
    }
}

pub(super) struct Trace {
    inner: RefCell<Capture>,
    temporal: bool,
    slot: u8,
    jobs: u64,
    sprites: u64,
}

#[derive(Default)]
struct Capture {
    graph: Graph,
    audit: Audit,
    ids: BTreeMap<Key, (Id, Shape)>,
    error: Option<String>,
}

impl Capture {
    fn resource(
        &mut self,
        key: Key,
        shape: Shape,
        import: Option<&'static str>,
        layout: Option<Layout>,
    ) -> Result<Id> {
        if let Some(&(id, registered)) = self.ids.get(&key) {
            ensure!(registered == shape, "Inconsistent forest resource {key:?}");
            return Ok(id);
        }
        let id = self
            .graph
            .resource(format!("{key:?}"), shape, import, layout)?;
        self.ids.insert(key, (id, shape));
        Ok(id)
    }

    fn texture(
        &mut self,
        key: Key,
        texture: &Texture,
        import: Option<&'static str>,
        layout: Option<Layout>,
    ) -> Result<Id> {
        self.resource(key, texture_shape(texture.desc), import, layout)
    }
    fn attachment(&mut self, key: Key, a: &targets::Attachment, defined: bool) -> Result<Id> {
        let id = self.texture(
            key,
            &a.texture,
            defined.then_some("previous_successful_submission"),
            a.graph_layout(),
        )?;
        self.audit.track(id, key, &a.texture.raw, a.state)?;
        Ok(id)
    }

    fn views(&mut self, t: &Targets) -> Result<()> {
        use targets::{EMBER_DEPTH, MAIN_DEPTH, MIRROR_DEPTH};
        let mut add = |handle, key: Key, region, usage| {
            let id = self
                .ids
                .get(&key)
                .context("Missing target view resource")?
                .0;
            self.audit.view(handle, (id, region, usage))
        };
        for (source, start, count) in [(Source::Sun, 0, 2), (Source::Local, 2, 12)] {
            for face in 0..count {
                add(
                    t.dsv.cpu(start + face),
                    source.into(),
                    Region::layer(face as u16),
                    CLEAR_DEPTH,
                )?;
            }
        }
        add(
            t.dsv.cpu(MAIN_DEPTH),
            Source::Depth.into(),
            Region::Whole,
            CLEAR_DEPTH,
        )?;
        add(
            t.dsv.cpu(EMBER_DEPTH),
            Source::Depth.into(),
            Region::Whole,
            DEPTH_TEST,
        )?;
        add(
            t.dsv.cpu(MIRROR_DEPTH),
            Key::ReflectionDepth,
            Region::Whole,
            CLEAR_DEPTH,
        )?;
        let mut colour =
            |target: &targets::Colour, key: Key| add(target.rtv, key, Region::Whole, CLEAR_COLOUR);
        for (i, bounce) in t.bounce.iter().enumerate() {
            colour(bounce, Source::Bounce(i as u8).into())?;
        }
        colour(&t.msaa, Key::Msaa)?;
        colour(&t.reflection, Source::Reflection.into())?;
        colour(&t.glow, Source::Glow.into())?;
        colour(&t.film, Source::Film.into())?;
        if let Some(history) = &t.history {
            for (i, prev) in history.colour.iter().enumerate() {
                colour(prev, Source::HistoryColour(i as u8).into())?;
            }
            colour(&history.motion, Source::Motion.into())?;
        }
        if let Some(output) = &t.output {
            colour(output, Key::Offscreen)?;
        }
        Ok(())
    }

    fn buffer(
        &mut self,
        key: Key,
        bytes: u64,
        import: Option<(&'static str, Layout)>,
    ) -> Result<Id> {
        self.resource(
            key,
            Shape::Buffer { bytes },
            import.map(|v| v.0),
            import.map(|v| v.1),
        )
    }

    fn pages(
        &mut self,
        prior: &BTreeMap<u64, u64>,
        current: BTreeMap<u64, u64>,
        work: &PageWork,
    ) -> Result<()> {
        let mut copies = 0;
        let mut bytes = 0;
        for (key, size) in current {
            let page = Key::Page(key);
            if let Some(old) = prior.get(&key) {
                ensure!(*old == size, "Resident mesh page changed size");
                self.buffer(page, size, Some(("resident_mesh_page", Layout::Input)))?;
            } else {
                if copies == 0 {
                    self.graph.pass("upload_mesh_pages")?;
                }
                let staging = Key::PageUpload(key);
                self.buffer(
                    staging,
                    size,
                    Some(("logical_cpu_staging_payload", Layout::CopySource)),
                )?;
                self.buffer(page, size, None)?;
                self.use_resource(staging, Region::Whole, COPY_FROM)?;
                self.use_resource(page, Region::Whole, COPY_TO)?;
                copies += 1;
                bytes += size;
            }
        }
        ensure!(
            copies == work.pages && bytes == work.bytes,
            "Mesh page transfer accounting mismatch"
        );
        Ok(())
    }

    fn use_resource(&mut self, key: Key, range: Region, usage: Usage) -> Result<()> {
        let &(id, _) = self
            .ids
            .get(&key)
            .with_context(|| format!("Undeclared forest resource {key:?}"))?;
        self.graph.access(id, range, usage)
    }
}

impl Trace {
    pub fn new(t: &Targets, frame: &Frame<'_>, i: usize, next: usize, prior: Option<Exit>) -> Self {
        let trace = Self {
            inner: RefCell::new(Capture {
                audit: Audit::new(t.lights_ready, t.history.is_some(), prior),
                ..Default::default()
            }),
            temporal: t.history.is_some(),
            slot: i as u8,
            jobs: frame.jobs.len() as u64,
            sprites: u64::from(frame.sprites) * SPRITE_BYTES,
        };
        trace.capture(|c| {
            c.attachment(Source::Sun.into(), &t.sun, false)?;
            c.attachment(Source::Local.into(), &t.local, t.lights_ready)?;
            c.attachment(Source::Wind.into(), &t.wind, t.wind_ready)?;
            for (i, image) in t.bounce.iter().enumerate() {
                c.attachment(
                    Source::Bounce(i as u8).into(),
                    &image.image,
                    i == 0 && t.lights_ready,
                )?;
            }
            c.attachment(Source::Depth.into(), &t.depth, false)?;
            c.attachment(Key::ReflectionDepth, &t.reflection_depth, false)?;
            c.attachment(
                Source::Reflection.into(),
                &t.reflection.image,
                t.lights_ready,
            )?;
            c.attachment(Key::Msaa, &t.msaa.image, false)?;
            c.attachment(Source::Hdr.into(), &t.hdr, false)?;
            c.attachment(Source::Glow.into(), &t.glow.image, t.lights_ready)?;
            c.attachment(Source::Film.into(), &t.film.image, false)?;
            if let Some(history) = &t.history {
                for (i, image) in history.colour.iter().enumerate() {
                    c.attachment(
                        Source::HistoryColour(i as u8).into(),
                        &image.image,
                        i != next && t.lights_ready,
                    )?;
                }
                c.attachment(Source::PreviousWind.into(), &history.wind, false)?;
                c.attachment(Source::Motion.into(), &history.motion.image, false)?;
            }
            if let Some(output) = &t.output {
                c.attachment(Key::Offscreen, &output.image, false)?;
            }
            c.views(t)?;
            let sprites = c.resource(
                Source::Sprites.into(),
                Shape::Buffer {
                    bytes: u64::from(MAX_SPRITES) * SPRITE_BYTES,
                },
                None,
                Some(Layout::Common),
            )?;
            c.audit.track(
                sprites,
                Source::Sprites.into(),
                &t.sprites,
                D3D12_RESOURCE_STATE_COMMON,
            )?;
            let upload = Some(("validated_frame_upload", Layout::Input));
            c.buffer(
                Key::Camera,
                (frame.cameras.len() * CAMERA_STEP) as u64,
                upload,
            )?;
            c.buffer(Key::Instances, frame.instances.len() as u64, upload)?;
            if trace.jobs > 0 {
                c.buffer(Source::Jobs(trace.slot).into(), trace.jobs, upload)?;
            }
            Ok(())
        });
        trace
    }

    fn capture(&self, f: impl FnOnce(&mut Capture) -> Result<()>) {
        let mut inner = self.inner.borrow_mut();
        if inner.error.is_none()
            && let Err(error) = f(&mut inner)
        {
            inner.error = Some(error.to_string());
        }
    }

    pub fn pass(&self, name: &'static str) {
        self.capture(|c| {
            c.audit.pass(c.graph.pass_count());
            c.graph.pass(name)
        });
    }

    pub fn inspect(&self, f: impl FnOnce(&mut Audit) -> Result<()>) {
        self.capture(|c| f(&mut c.audit));
    }

    pub fn draw(&self) {
        self.inspect(Audit::draw);
    }

    pub fn dispatch(&self, sprites: &ID3D12Resource) {
        self.inspect(|a| a.dispatch(sprites, self.sprites));
    }

    pub fn access(&self, key: impl Into<Key>, range: Region, usage: Usage) {
        self.capture(|c| c.use_resource(key.into(), range, usage));
    }

    pub fn transfer_buffer(&self, key: Key, bytes: u64, input: bool) {
        self.capture(|c| {
            let origin = input.then_some(("logical_cpu_staging_payload", Layout::CopySource));
            c.buffer(key, bytes, origin)?;
            c.use_resource(key, Region::Whole, if input { COPY_FROM } else { COPY_TO })
        });
    }

    pub fn back_buffer(&self, buffer: &ID3D12Resource, rtv: D3D12_CPU_DESCRIPTOR_HANDLE) {
        self.capture(|c| {
            // SAFETY: The currently selected back buffer stays alive through submission.
            let desc = unsafe { buffer.GetDesc() };
            let id = c.resource(
                Key::BackBuffer,
                texture_shape(desc),
                None,
                Some(Layout::Present),
            )?;
            c.audit
                .track(id, Key::BackBuffer, buffer, D3D12_RESOURCE_STATE_PRESENT)?;
            c.audit.view(rtv, (id, Region::Whole, CLEAR_COLOUR))?;
            c.use_resource(Key::BackBuffer, Region::Whole, CLEAR_COLOUR)
        });
    }
    pub fn bind(
        &self,
        assets: &Assets,
        table: Handle,
        pipeline: &Pipeline,
        view: usize,
        compute: bool,
    ) {
        self.capture(|c| {
            c.audit.bind(compute);
            let p = &pipeline.bindings;
            let sources = table
                .sources(p.srvs)
                .context("Bound SRV layout differs from the recorded pipeline")?;
            let camera = |c: &mut Capture, i: usize| {
                let start = (i * CAMERA_STEP) as u64;
                c.use_resource(
                    Key::Camera,
                    Region::Buffer {
                        start,
                        end: start + CAMERA_STEP as u64,
                    },
                    CAMERA,
                )
            };
            if p.camera.is_some() {
                camera(c, view)?;
            }
            if p.previous.is_some() {
                camera(c, 0)?;
            }
            for source in sources.map(|s| s.physical(self.temporal)) {
                let key = source.into();
                let import = Some("resident_material_or_environment_upload");
                let range = match source {
                    Source::Sky => {
                        c.texture(
                            key,
                            assets.sky.as_ref().context("Missing sky for trace")?,
                            import,
                            Some(Layout::Shader),
                        )?;
                        Region::Whole
                    }
                    Source::Ambient => {
                        c.texture(
                            key,
                            assets
                                .ambient
                                .as_ref()
                                .context("Missing terrain field for trace")?,
                            import,
                            Some(Layout::Shader),
                        )?;
                        Region::Whole
                    }
                    Source::Material(i, channel) => {
                        c.texture(
                            key,
                            &assets.sets[usize::from(i)].maps[usize::from(channel)],
                            import,
                            Some(Layout::Shader),
                        )?;
                        Region::Whole
                    }
                    Source::Sprites => Region::Buffer {
                        start: 0,
                        end: self.sprites,
                    },
                    Source::Jobs(_) => Region::Buffer {
                        start: 0,
                        end: self.jobs,
                    },
                    _ => Region::Whole,
                };
                let usage = match source {
                    Source::Depth => DEPTH_SAMPLE,
                    Source::Sprites => VERTEX_SHADER,
                    Source::Jobs(_) => RAW_UPLOAD,
                    _ if compute => COMPUTE,
                    _ => SHADER,
                };
                c.use_resource(key, range, usage)?;
                if !matches!(
                    source,
                    Source::Sky | Source::Ambient | Source::Material(..) | Source::Jobs(_)
                ) {
                    c.audit.shader_read((c.ids[&key].0, range, usage))?;
                }
            }
            Ok(())
        });
    }

    pub fn sprites(&self) {
        self.access(
            Source::Sprites,
            Region::Buffer {
                start: 0,
                end: self.sprites,
            },
            UAV_WRITE,
        );
    }

    pub fn pages(&self, prior: &BTreeMap<u64, u64>, current: BTreeMap<u64, u64>, work: &PageWork) {
        self.capture(|c| c.pages(prior, current, work));
    }

    pub fn indexed(&self, mesh: &MeshDraw<'_>, material: usize) {
        self.capture(|c| {
            let page = Key::Page(mesh.key);
            let flags = Key::MaterialFlags(material as u8);
            c.buffer(flags, 16, Some(("resident_material_flags", Layout::Input)))?;
            c.use_resource(flags, Region::Whole, CAMERA)?;
            c.use_resource(
                page,
                Region::Buffer {
                    start: mesh.vertices.start,
                    end: mesh.vertices.end,
                },
                VERTEX,
            )?;
            c.use_resource(
                page,
                Region::Buffer {
                    start: mesh.indices.start,
                    end: mesh.indices.end,
                },
                INDEX,
            )?;
            c.use_resource(
                Key::Instances,
                Region::Buffer {
                    start: u64::from(mesh.instances.start) * 64,
                    end: u64::from(mesh.instances.end) * 64,
                },
                VERTEX,
            )
        });
    }

    pub fn report(self, exit: &mut Option<Exit>) -> Value {
        let Capture {
            graph,
            audit,
            error,
            ..
        } = self.inner.into_inner();
        let mut failure = error;
        let mut report = graph.report().unwrap_or_else(|e| {
            failure.get_or_insert_with(|| e.to_string());
            graph.labels()
        });
        if failure.is_none() {
            match audit.finish(&graph) {
                Ok((checks, next)) => {
                    report["barriers"] = checks;
                    *exit = Some(next);
                    return report;
                }
                Err(e) => failure = Some(e.to_string()),
            }
        }
        *exit = None;
        report["valid"] = json!(false);
        report["error"] = json!(failure);
        report["barriers"] = audit.partial();
        report
    }
}

fn texture_shape(desc: D3D12_RESOURCE_DESC) -> Shape {
    let volume = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    Shape::Texture {
        width: desc.Width,
        height: desc.Height,
        depth: if volume { desc.DepthOrArraySize } else { 1 },
        mips: desc.MipLevels,
        layers: if volume { 1 } else { desc.DepthOrArraySize },
        samples: desc.SampleDesc.Count,
        format: desc.Format.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "run with Windows Graphics Tools on the software adapter"]
    fn an_unobserved_barrier_breaks_the_recorded_chain_but_the_list_is_valid() -> Result<()> {
        let platform = Platform::open(Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        })?;
        let queue = Queue::new(&platform.device)?;
        let dest = D3D12_RESOURCE_STATE_COPY_DEST;
        let texture = Texture::new(
            &platform.device,
            Texture::image(DXGI_FORMAT_R8G8B8A8_UNORM, [4, 4]),
            dest,
            None,
        )?;
        let mut run = Lifetime {
            platform,
            queue: ManuallyDrop::new(queue),
            resources: ManuallyDrop::new(texture),
        };
        for skip in [false, true] {
            let trace = Trace {
                inner: RefCell::new(Capture::default()),
                temporal: false,
                slot: 0,
                jobs: 0,
                sprites: 0,
            };
            let raw = &run.resources.raw;
            trace.inspect(|a| a.track(0, Source::Wind.into(), raw, dest));
            let index = run.queue.index();
            let slot = run.queue.start()?;
            let commands = audit::Recording::new(&slot.list, Some(&trace));
            if skip {
                // Omit only the observer callback, keeping the submitted WARP list valid.
                crate::resource::transition(&slot.list, raw, dest, SAMPLED);
            } else {
                commands.transition(raw, dest, SAMPLED);
            }
            commands.transition(raw, SAMPLED, SAMPLED);
            commands.transition(raw, SAMPLED, dest);
            run.queue.submit()?;
            run.queue.retire(&run.platform, index)?;
            if skip {
                let mut next = None;
                let invalid = trace.report(&mut next);
                assert_eq!(invalid["valid"], false);
                assert!(invalid["error"].as_str().unwrap().contains("starts at"));
                assert_eq!(invalid["barriers"]["partial"], true);
                assert_eq!(invalid["barriers"]["states"][0]["name"], "Srv(Wind)");
                assert!(next.is_none());
            } else {
                let capture = trace.inner.borrow();
                assert!(capture.error.is_none());
                assert_eq!(capture.audit.barrier_count(), 2);
            }
        }
        assert_eq!(run.platform.check_messages()?, 0);
        Ok(())
    }

    #[test]
    fn an_invalid_partial_graph_keeps_labels_and_the_first_failure() -> Result<()> {
        let trace = Trace {
            inner: RefCell::new(Capture::default()),
            temporal: false,
            slot: 0,
            jobs: 0,
            sprites: 0,
        };
        let mut c = trace.inner.borrow_mut();
        c.buffer(Key::Readback, 4, None)?;
        drop(c);
        trace.pass("previous");
        trace.access(Key::Readback, Region::Whole, COPY_FROM);
        trace.inspect(|_| anyhow::bail!("first failure"));
        trace.inspect(|_| anyhow::bail!("second failure"));
        let mut exit = Some(Exit::new());
        let report = trace.report(&mut exit);
        assert_eq!(report["valid"], false);
        assert_eq!(report["error"], "first failure");
        assert_eq!(report["passes"][0]["name"], "previous");
        assert_eq!(report["resources"][0]["name"], "Readback");
        assert_eq!(report["barriers"]["partial"], true);
        assert!(exit.is_none());
        Ok(())
    }

    #[test]
    fn graph_mesh_copies_match_page_accounting_and_initialize_only_new_pages() -> Result<()> {
        let old = BTreeMap::from([(2, 640), (9, 64)]);
        let current = BTreeMap::from([(1, 96), (2, 640)]);
        let work = PageWork {
            pages: 1,
            bytes: 96,
            ..Default::default()
        };
        let mut c = Capture::default();
        c.pages(&old, current.clone(), &work)?;
        c.graph.pass("draw")?;
        c.use_resource(Key::Page(1), Region::Buffer { start: 0, end: 72 }, VERTEX)?;
        c.use_resource(Key::Page(2), Region::Whole, INDEX)?;
        assert!(c.use_resource(Key::Page(9), Region::Whole, INDEX).is_err());
        let report = c.graph.report()?;
        assert_eq!(report["passes"][0]["name"], "upload_mesh_pages");
        assert_eq!(report["passes"][0]["accesses"].as_array().unwrap().len(), 2);
        let edges = report["dependencies"].as_array().unwrap();
        assert!(
            edges
                .iter()
                .any(|edge| edge["kind"] == "Raw" && edge["start"] == 0 && edge["end"] == 72)
        );
        assert!(
            Capture::default()
                .pages(&old, current.clone(), &PageWork::default())
                .is_err()
        );
        let mut warm = Capture::default();
        warm.pages(&current, current.clone(), &PageWork::default())?;
        assert_eq!(warm.graph.report()?["passes"], json!([]));
        Ok(())
    }
}
