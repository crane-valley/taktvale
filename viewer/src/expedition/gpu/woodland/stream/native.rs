use super::{Core, Model, NEAR, Site, Storage, Views};
use anyhow::Result;
use serde_json::Value;
use std::{ops::Range, sync::Arc};

mod sprays;
mod water;

#[derive(Clone)]
struct Cpu;

impl Storage for Cpu {
    type Blob = Arc<Vec<u8>>;

    fn store(&self, data: Vec<u8>) -> Self::Blob {
        Arc::new(data)
    }

    fn extend_pinned(model: &mut Model<Self>, spare: u64) {
        if let Some(bytes) = Arc::get_mut(&mut model.buffer) {
            sprays::append(bytes, &mut model.pieces, spare);
        }
    }

    fn size(buffer: &Self::Blob) -> u64 {
        buffer.len() as u64
    }
}

pub(crate) struct NativeDraw<'a> {
    pub(crate) key: u64,
    pub(crate) page: &'a Arc<Vec<u8>>,
    pub(crate) material: &'a str,
    pub(crate) vertices: Range<u64>,
    pub(crate) indices: Range<u64>,
    pub(crate) index_count: u32,
    pub(crate) instances: Range<u32>,
}

#[derive(Default, Clone, Copy, serde::Serialize)]
pub(crate) struct Activity {
    pub pending: usize,
    pub worker_pages: u64,
    pub worker_ns: u64,
    pub accepted_bytes: u64,
    pub fallback_instances: u64,
}

pub(crate) struct Native {
    core: Core<Cpu>,
    receivers: water::Receivers,
    pub activity: Activity,
}

impl Native {
    pub(crate) fn new(lean: bool, site: &Site) -> Result<Self> {
        let terrain = super::Geometry::terrain(site.ground, lean);
        Ok(Self {
            receivers: water::Receivers::new(&terrain),
            core: Core::new(Cpu, lean, site, terrain)?,
            activity: Activity::default(),
        })
    }

    pub(crate) fn prepare(
        &mut self,
        site: &Arc<Site>,
        view: &Views,
        reflect: bool,
        settle: bool,
    ) -> Result<()> {
        let before = &self.core.resident;
        let (pages, fallbacks) = (before.asynchronous, before.fallbacks);
        self.core.prepare(site, view, reflect, settle)?;
        let after = &self.core.resident;
        self.activity = Activity {
            pending: after.pending.len(),
            worker_pages: after.asynchronous - pages,
            worker_ns: after.worker_ns,
            accepted_bytes: after.accepted_bytes,
            fallback_instances: after.fallbacks - fallbacks,
        };
        Ok(())
    }

    pub(crate) fn water_visible(&self, views: &Views, height: u32) -> bool {
        self.receivers.visible(views.main, height)
    }

    pub(crate) fn triangles(&self) -> [u64; 4] {
        self.core.triangles()
    }

    pub(crate) fn profile(&self) -> Value {
        self.core.profile()
    }

    pub(crate) fn skip(&mut self, index: usize) {
        self.core.skip(index);
    }

    pub(crate) fn instances(&self) -> &[u8] {
        &self.core.bytes
    }

    // Keys identify pages within one stream and include its generated scenery.
    pub(crate) fn resident_keys(&self) -> impl Iterator<Item = u64> + '_ {
        self.core
            .scene
            .iter()
            .map(|(_, draw)| draw.key)
            .chain(self.core.resident.pages.keys().copied())
    }

    pub(crate) fn visit<'a>(
        &'a self,
        index: usize,
        mut visitor: impl FnMut(NativeDraw<'a>) -> Result<()>,
    ) -> Result<()> {
        for (mesh, draw) in self.core.draws(index) {
            for piece in &mesh.pieces {
                visitor(NativeDraw {
                    key: draw.key,
                    page: &mesh.buffer,
                    material: &piece.name,
                    vertices: piece.vertices.clone(),
                    indices: if index == NEAR {
                        piece.near.as_ref().unwrap_or(&piece.indices).clone()
                    } else {
                        piece.indices.clone()
                    },
                    index_count: piece.n,
                    instances: draw.items.clone(),
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        creek::ground::Geometry,
        forest_pack::{Group, STRIDE},
    };

    #[test]
    #[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK, CPU only"]
    fn stored_and_resident_bytes_follow_sync_and_worker_loads() -> Result<()> {
        use super::super::paging::Resident;
        use crate::{creek::scene::Scene, forest_pack::Pack};
        let file = std::env::var("TAKTVALE_TEST_FIR_CREEK_PACK")?;
        let site = Arc::new(Site::build(
            Scene::read(None)?,
            Pack::open(std::path::Path::new(&file))?,
        )?);
        let mut resident = Resident::open(Cpu, &site, false)?;
        resident.begin(0, true)?;
        for (sync, name) in [(true, "fir-0"), (false, "fir-1")] {
            let page = &site.pack.index.models[name].levels[0];
            let before = resident.bytes;
            assert_eq!(resident.request(&site, name, 1, sync, true)?, sync);
            if !sync {
                resident.begin(2, true)?;
                assert_eq!(resident.asynchronous, 1);
            }
            assert_eq!(resident.read_bytes, page.region.length);
            assert_eq!(resident.accepted_bytes, page.decoded_bytes());
            assert_eq!(resident.bytes - before, page.decoded_bytes());
            assert!(resident.bytes <= resident.budget);
            resident.begin(3, true)?;
            assert_eq!((resident.read_bytes, resident.accepted_bytes), (0, 0));
        }
        Ok(())
    }

    #[test]
    fn native_geometry_preserves_full_pages_and_per_material_ranges() {
        let groups = [
            Group {
                material: "bark".into(),
                vertices: 3,
                indices: 3,
            },
            Group {
                material: "needles".into(),
                vertices: 4,
                indices: 6,
            },
        ];
        let bark = 3 * STRIDE;
        let needles = bark + 12;
        let last_vertices = needles + 4 * STRIDE;
        let end = last_vertices + 24;
        let bytes = vec![3; end];
        let data = bytes.as_ptr();
        let model = Model::create(&Cpu, bytes, &groups);
        assert_eq!(model.buffer.as_ptr(), data);
        assert_eq!(model.buffer.len(), end);
        assert_eq!(model.pieces[0].name, "bark");
        assert_eq!(model.pieces[0].vertices, 0..bark as u64);
        assert_eq!(model.pieces[0].indices, bark as u64..needles as u64);
        assert_eq!(model.pieces[1].name, "needles");
        assert_eq!(
            model.pieces[1].vertices,
            needles as u64..last_vertices as u64
        );
        assert_eq!(model.pieces[1].indices, last_vertices as u64..end as u64);
        assert_eq!(model.pieces[1].n, 6);
    }

    #[test]
    fn generated_geometry_appends_little_endian_indices() {
        let model = Model::generated(
            &Cpu,
            Geometry {
                bytes: vec![0; 3 * STRIDE],
                indices: vec![0, 2, 1],
            },
            "trail",
        );
        let piece = &model.pieces[0];
        assert_eq!(piece.vertices, 0..(3 * STRIDE) as u64);
        assert_eq!(piece.indices, (3 * STRIDE) as u64..(3 * STRIDE + 12) as u64);
        assert_eq!(
            &model.buffer[3 * STRIDE..],
            &[0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0]
        );
    }
}
