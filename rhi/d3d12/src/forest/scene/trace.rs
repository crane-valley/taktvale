//! Optional observation of the forest recorder. Resource keys are logical names, not GPU handles.
use super::{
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
        self.texture(
            key,
            &a.texture,
            defined.then_some("previous_successful_submission"),
            a.graph_layout(),
        )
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
    pub fn new(t: &Targets, frame: &Frame<'_>, i: usize, next: usize) -> Self {
        let trace = Self {
            inner: RefCell::new(Capture::default()),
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
            c.resource(
                Source::Sprites.into(),
                Shape::Buffer {
                    bytes: u64::from(MAX_SPRITES) * SPRITE_BYTES,
                },
                None,
                Some(Layout::Common),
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
        self.capture(|c| c.graph.pass(name));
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

    pub fn back_buffer(&self, buffer: &ID3D12Resource) {
        self.capture(|c| {
            // SAFETY: The currently selected back buffer stays alive through submission.
            let desc = unsafe { buffer.GetDesc() };
            c.resource(
                Key::BackBuffer,
                texture_shape(desc),
                None,
                Some(Layout::Present),
            )?;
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

    pub fn report(self) -> Value {
        let Capture { graph, error, .. } = self.inner.into_inner();
        let result = error.map_or_else(|| graph.report(), |e| Err(anyhow::anyhow!(e)));
        result.unwrap_or_else(
            |error| json!({"version":1,"valid":false,"queue":"direct","error":error.to_string()}),
        )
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
