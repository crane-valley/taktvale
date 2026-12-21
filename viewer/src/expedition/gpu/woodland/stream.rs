use super::*;
use crate::creek::{ground::Geometry, site::Instance};
use crate::forest_pack::{Group, Page, STRIDE};
#[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
mod native;
#[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
pub(crate) use native::{Native, NativeDraw};
mod paging;
use paging::Resident;
use std::ops::Range;

pub const MAIN: usize = 0;
pub const MIRROR: usize = 1;
pub const NEAR: usize = 2;
pub const FAR: usize = 3;

const GENERATED_PAGE: u64 = 1 << 63;
const _: () = assert!(GENERATED_PAGE > crate::forest_pack::MAX_FILE);
const INSTANCE_BYTES: usize = 64;

trait Storage: Clone + Send + 'static {
    type Blob: Send + 'static;
    fn store(&self, data: Vec<u8>) -> Self::Blob;
    fn size(buffer: &Self::Blob) -> u64;
}

impl Storage for Device {
    type Blob = Buffer;

    fn store(&self, data: Vec<u8>) -> Buffer {
        self.create_buffer_init(&BufferInitDescriptor {
            label: Some("Fir Creek detail level"),
            contents: &data,
            usage: BufferUsages::VERTEX | BufferUsages::INDEX,
        })
    }

    fn size(buffer: &Buffer) -> u64 {
        buffer.size()
    }
}

struct Piece {
    name: String,
    vertices: Range<u64>,
    indices: Range<u64>,
    n: u32,
}

struct Model<S: Storage> {
    buffer: S::Blob,
    pieces: Vec<Piece>,
    used: u64,
}

impl<S: Storage> Model<S> {
    fn create(storage: &S, data: Vec<u8>, parts: &[Group]) -> Self {
        let mut at = 0;
        let mut pieces = Vec::with_capacity(parts.len());
        for part in parts {
            let vertices = at + STRIDE as u64 * u64::from(part.vertices);
            let end = vertices + 4 * u64::from(part.indices);
            pieces.push(Piece {
                name: part.material.clone(),
                vertices: at..vertices,
                indices: vertices..end,
                n: part.indices,
            });
            at = end;
        }
        Self {
            buffer: storage.store(data),
            pieces,
            used: 0,
        }
    }

    fn generated(storage: &S, mut mesh: Geometry, key: &str) -> Self {
        let part = Group {
            material: key.into(),
            vertices: (mesh.bytes.len() / STRIDE) as u32,
            indices: mesh.indices.len() as u32,
        };
        for n in mesh.indices {
            mesh.bytes.extend(n.to_le_bytes());
        }
        Self::create(storage, mesh.bytes, &[part])
    }

    fn size(&self) -> u64 {
        S::size(&self.buffer)
    }
}

impl Model<Device> {
    fn draw(&self, pass: &mut RenderPass<'_>, maps: &Surfaces, items: &Range<u32>) {
        for piece in &self.pieces {
            pass.set_vertex_buffer(0, self.buffer.slice(piece.vertices.clone()));
            pass.set_index_buffer(
                self.buffer.slice(piece.indices.clone()),
                IndexFormat::Uint32,
            );
            pass.set_bind_group(1, &maps.maps[&piece.name], &[]);
            pass.draw_indexed(0..piece.n, 0, items.clone());
        }
    }
}

struct Selection {
    high: f32,
    medium: f32,
    end: f32,
    casts: bool,
}
fn selection(name: &str, lean: bool) -> Selection {
    let (high, medium, end, casts) = match name.split('-').next().unwrap() {
        "fir" => (11., 34., 84., true),
        "young" => (if lean { 0. } else { 3.3 }, 25., 62., true),
        "sapling" => (if lean { 0. } else { 2.3 }, 14., 26., false),
        "boulder" => (6., 18., 46., true),
        "stone" => (3.2, 9., 24., true),
        "fern" => (0., 0., 19., false),
        "twig" => (2., 6., 11., false),
        "grass" => (0., 0., 10., false),
        "moss" => (0., 0., 5.2, false),
        "sorrel" => (0., 0., 7.4, false),
        "root" => (3., 9., 16., false),
        "snag" => (5.5, 14., 39., true),
        _ => (7., 17., 40., true),
    };
    let gain = if lean { 0.71 } else { 1. };
    Selection {
        high: high * gain,
        medium: medium * gain,
        end: end * gain,
        casts,
    }
}

// Adjacent levels own complementary screen samples during the transition.
// The integer part of style.w remains the instance kind in every pass.
impl Selection {
    fn blend(&self, level: usize, last: usize, reach: f32) -> f32 {
        let boundary = if level == last {
            self.end
        } else if level == 0 {
            self.high
        } else {
            self.medium
        };
        let width = (boundary * 0.17).clamp(0.46, 3.6);
        // Snap before adding either kind so the shader recovers exactly complementary thresholds.
        let fade = crate::creek::ground::smooth(boundary - width, boundary, reach);
        (fade * 16384.).round() / 65536.
    }
}

fn visible(lens: Lens, centre: V, r: f32) -> bool {
    let p = centre - lens.eye;
    let z = p.dot(lens.forward);
    let x = lens.aspect / lens.focal;
    let y = 1. / lens.focal;
    z > -r
        && p.dot(lens.right).abs() <= z * x + r * (1. + x * x).sqrt()
        && p.dot(lens.up).abs() <= z * y + r * (1. + y * y).sqrt()
}
// A tall trunk can touch the sphere frustum even when every branch is behind us.
fn in_view(lens: Lens, c: V, pose: Instance, ext: V) -> bool {
    let rel = c - lens.eye;
    let x = lens.forward * (lens.aspect / lens.focal);
    let y = lens.forward * (1. / lens.focal);
    let margin = if matches!(pose.kind, 2 | 3) {
        0.98
    } else {
        0.26
    };
    [x + lens.right, x - lens.right, y + lens.up, y - lens.up]
        .into_iter()
        .all(|plane| {
            let span = plane.dot(pose.basis[0]).abs() * ext.0
                + plane.dot(pose.basis[1]).abs() * ext.1
                + plane.dot(pose.basis[2]).abs() * ext.2;
            rel.dot(plane) + span + margin * plane.length() >= 0.
        })
}
struct Draw {
    key: u64,
    items: Range<u32>,
}
#[derive(Default)]
struct Pass {
    draws: Vec<Draw>,
    triangles: u64,
    counts: [u32; 3],
}

struct Core<S: Storage> {
    scene: Vec<(Model<S>, Draw)>,
    resident: Resident<S>,
    frames: u64,
    capacity: u64,
    bytes: Vec<u8>,
    base: usize,
    passes: [Pass; 4],
    camp: Vec<Draw>,
    lean: bool,
}
impl<S: Storage> Core<S> {
    fn new(storage: S, lean: bool, site: &Site) -> Result<Self> {
        let mut bytes = vec![];
        let mut scene = Vec::new();
        let mut add = |mesh: Geometry, key: &str, item: Instance| {
            let i = (bytes.len() / INSTANCE_BYTES) as u32;
            item.write(&mut bytes);
            let draw = Draw {
                key: GENERATED_PAGE | scene.len() as u64,
                items: i..i + 1,
            };
            scene.push((Model::generated(&storage, mesh, key), draw));
        };
        add(
            Geometry::terrain(site.ground, lean),
            "trail",
            Instance::new(V::default(), 0., 1., 0),
        );
        for (mesh, key, item) in crate::creek::shelter::build(site) {
            add(mesh, key, item);
        }
        let mut camp = vec![];
        let mut triangles = 0;
        for (name, items) in &site.props {
            if matches!(
                name.split('-').next().unwrap(),
                "moss" | "twig" | "grass" | "sorrel" | "lantern"
            ) {
                continue;
            }
            let start = (bytes.len() / INSTANCE_BYTES) as u32;
            for &item in items {
                let delta = item.pos - site.fire;
                if !matches!(item.kind, 10 | 13) && delta.0.hypot(delta.2) < 6.4 {
                    item.write(&mut bytes);
                }
            }
            let end = (bytes.len() / INSTANCE_BYTES) as u32;
            if start == end {
                continue;
            }
            let levels = &site.pack.index.models[name].levels;
            let page = &levels[1.min(levels.len() - 1)];
            triangles += u64::from(end - start) * u64::from(page.triangles());
            ensure!(triangles < 4_000_000, "Too many local light casters");
            camp.push(Draw {
                key: page.region.start,
                items: start..end,
            });
        }
        let base = bytes.len();
        let capacity = (site.count() * INSTANCE_BYTES * 5 + base) as u64;
        let resident = Resident::open(storage, site, lean)?;
        Ok(Self {
            scene,
            resident,
            camp,
            frames: 0,
            capacity,
            bytes,
            base,
            passes: Default::default(),
            lean,
        })
    }
    pub fn triangles(&self) -> [u64; 4] {
        self.passes.each_ref().map(|p| p.triangles)
    }
    pub fn skip(&mut self, index: usize) {
        let p = &mut self.passes[index];
        p.draws.clear();
        p.triangles = 0;
        p.counts = [0; 3];
    }
    pub fn profile(&self) -> Value {
        let r = &self.resident;
        let passes:Vec<_>=self.passes.iter().map(|p|{
            let mut surfaces=BTreeMap::<&str,u64>::new();
            if p.triangles>0{
                for (mesh,_) in &self.scene{
                    for piece in &mesh.pieces{*surfaces.entry(&piece.name).or_default()+=u64::from(piece.n/3);}
                }
                for draw in &p.draws{
                    for piece in &r.pages[&draw.key].pieces{
                        *surfaces.entry(&piece.name).or_default()+=u64::from(piece.n/3)*draw.items.len()as u64;
                    }
                }
            }
            json!({"triangles":p.triangles,"batches":p.draws.len(),"instances_by_level":p.counts,"triangles_by_material":surfaces})
        }).collect();
        json!({"mesh_budget":r.budget,"fixed_mesh_bytes":r.pinned,"pending":r.pending.len(),
            "background_uploads":r.asynchronous,"fallback_instances":r.fallbacks,"mesh_bytes":r.bytes,"peak_mesh_bytes":r.peak,"pages":r.pages.len(),
            "uploads":r.loads,"read_bytes":r.just_read,"evictions":r.evictions,
            "instances_bytes":self.capacity,"used_bytes":self.bytes.len(),"passes":passes,
            "terrain_and_shelter":self.scene.iter().map(|a|a.0.size()).sum::<u64>()})
    }
    pub fn prepare(
        &mut self,
        site: &Arc<Site>,
        view: &Views,
        reflect: bool,
        settle: bool,
    ) -> Result<()> {
        self.frames += 1;
        let wait = settle || self.frames == 1;
        self.resident.begin(self.frames, wait)?;
        self.bytes.truncate(self.base);
        for (index, p) in self.passes.iter_mut().enumerate() {
            p.draws.clear();
            p.counts = [0; 3];
            p.triangles = if index == MIRROR && !reflect {
                0
            } else {
                self.scene
                    .iter()
                    .flat_map(|a| &a.0.pieces)
                    .map(|piece| u64::from(piece.n / 3))
                    .sum()
            };
        }
        let mut list: [[Vec<(Instance, f32)>; 3]; 4] = Default::default();
        for (name, placements) in &site.props {
            let asset = &site.pack.index.models[name];
            let sel = selection(name, self.lean);
            let lo = crate::creek::scene::vec3(asset.min);
            let hi = crate::creek::scene::vec3(asset.max);
            let centre = (hi + lo) * 0.5;
            let radius = (hi - lo).length() * 0.5;
            let last = asset.levels.len() - 1;
            let family = name.split('-').next().unwrap();
            // Only allow small debris to use a sub-footprint cluster here.
            // Larger landmarks retain their contact and silhouette geometry.
            let coarse_cell = match family {
                "stone" | "twig" | "root" => crate::forest_pack::cluster_cells(family).unwrap()[1],
                _ => f32::INFINITY,
            };
            for &pose in placements {
                let scale = pose.basis[0].length();
                let delta = pose.pos - view.main.eye;
                let divisor = scale.clamp(0.34, 1.34);
                let limit = sel.end * divisor + 0.001;
                if delta.0 * delta.0 + delta.2 * delta.2 > limit * limit {
                    continue;
                }
                let distance = delta.0.hypot(delta.2);
                let reach = distance / divisor;
                if reach > sel.end {
                    continue;
                }
                let c = pose.transform(centre);
                let r = radius * pose.basis.iter().map(|a| a.length()).fold(0., f32::max) + 0.14;
                let detail = if reach < sel.high {
                    0
                } else if reach < sel.medium {
                    1
                } else {
                    2
                };
                let mut main = detail.min(last);
                if last > 0
                    && sel.high > 0.
                    && reach < sel.high + 2.8 / scale.max(0.4)
                    && !self
                        .resident
                        .request(site, name, self.frames, wait, main == 0)?
                {
                    main = main.max(1);
                }
                let inside = |lens: Lens| {
                    visible(lens, c, r) && (r < 1.2 || in_view(lens, c, pose, (hi - lo) * 0.5))
                };
                if inside(view.main) {
                    let blend = sel.blend(main, last, reach);
                    list[MAIN][main].push((pose, blend));
                    if main < last && blend > 0. {
                        list[MAIN][main + 1].push((pose, 0.5 + blend));
                    }
                }
                let mid = 1.min(last);
                let tree = matches!(pose.kind, 2 | 3);
                if reflect && c.1 + r > 0. && inside(view.mirror) && (sel.casts || distance < 6.8) {
                    let level = if reach > 18. || (reach > 8. && pose.kind == 12) {
                        last
                    } else {
                        mid
                    };
                    list[MIRROR][level].push((pose, 0.));
                }
                if !sel.casts && distance >= 6.8 {
                    continue;
                }
                let sun = view.casters(c, pose, (hi - lo) * 0.5, r);
                if sun.near {
                    let top = reach < 3. && sel.casts && !matches!(pose.kind, 2 | 3);
                    // The tent filter spans four texels. Keep the coarse grid
                    // smaller than half that width along a model axis.
                    let level = if scale * coarse_cell < 1.6 * view.texel(0) {
                        last
                    } else if top {
                        main
                    } else if !tree && distance > 28. {
                        last
                    } else {
                        mid
                    };
                    list[NEAR][level].push((pose, 0.));
                }
                if sel.casts && sun.far {
                    let use_branches = tree
                        && views::reaches_walk(
                            pose.pos,
                            c + pose.basis[1] * ((hi.1 - lo.1) * 0.5),
                            view.sun,
                        );
                    list[FAR][if use_branches { mid } else { last }].push((pose, 0.));
                }
            }
            for (pass, group) in self.passes.iter_mut().zip(&mut list) {
                for (level, items) in group.iter_mut().enumerate() {
                    if items.is_empty() {
                        continue;
                    }
                    let page = &asset.levels[level];
                    ensure!(
                        self.resident.pages.contains_key(&page.region.start),
                        "Missing resident level"
                    );
                    let first = (self.bytes.len() / INSTANCE_BYTES) as u32;
                    let count = items.len() as u32;
                    for (item, blend) in items.drain(..) {
                        item.write_blend(&mut self.bytes, blend);
                    }
                    pass.draws.push(Draw {
                        key: page.region.start,
                        items: first..first + count,
                    });
                    pass.triangles += u64::from(count) * u64::from(page.triangles());
                    pass.counts[level] += count;
                }
            }
        }
        ensure!(
            self.resident.bytes <= self.resident.budget,
            "Forest detail budget exceeded"
        );
        ensure!(
            self.passes.iter().all(|p| p.triangles < 32_000_000),
            "Reduce local detail density"
        );
        Ok(())
    }
    fn draws(&self, index: usize) -> impl Iterator<Item = (&Model<S>, &Draw)> {
        let draws = if index < 4 {
            &self.passes[index].draws
        } else {
            &self.camp
        };
        self.scene.iter().map(|(mesh, draw)| (mesh, draw)).chain(
            draws
                .iter()
                .map(|draw| (&self.resident.pages[&draw.key], draw)),
        )
    }
}

pub struct Stream {
    core: Core<Device>,
    buffer: Buffer,
}

impl Stream {
    pub fn new(gpu: &Gpu, site: &Site) -> Result<Self> {
        let core = Core::new(gpu.device.clone(), gpu.look.lean, site)?;
        let buffer = gpu.device.create_buffer(&BufferDescriptor {
            label: Some("Forest instances"),
            size: core.capacity,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self { core, buffer })
    }

    pub fn triangles(&self) -> [u64; 4] {
        self.core.triangles()
    }

    pub fn skip(&mut self, index: usize) {
        self.core.skip(index);
    }

    pub fn profile(&self) -> Value {
        self.core.profile()
    }

    pub fn prepare(
        &mut self,
        gpu: &Gpu,
        site: &Arc<Site>,
        view: &Views,
        reflect: bool,
        settle: bool,
    ) -> Result<()> {
        self.core.prepare(site, view, reflect, settle)?;
        gpu.queue.write_buffer(&self.buffer, 0, &self.core.bytes);
        Ok(())
    }

    pub fn draw(&self, pass: &mut RenderPass<'_>, maps: &Surfaces, index: usize) {
        pass.set_vertex_buffer(1, self.buffer.slice(..));
        for (mesh, draw) in self.core.draws(index) {
            mesh.draw(pass, maps, &draw.items);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_pages_take_complementary_cover_and_preserve_the_kind() {
        for name in ["fir-1", "sapling-0", "boulder-4", "stone-0", "root-1"] {
            let ranges = selection(name, false);
            for (level, edge) in [ranges.high, ranges.medium, ranges.end]
                .into_iter()
                .enumerate()
            {
                assert_eq!(ranges.blend(level, 2, edge), 0.25);
                let mut last = 0.;
                for i in 0..=64 {
                    let value = ranges.blend(level, 2, edge * i as f32 / 64.);
                    assert!(value >= last && value <= 0.25);
                    let mut bytes = vec![];
                    let p = Instance::new(V::default(), 0., 1., 12);
                    p.write_blend(&mut bytes, value);
                    p.write_blend(&mut bytes, 0.5 + value);
                    let style = |i| f32::from_ne_bytes(bytes[i..i + 4].try_into().unwrap());
                    assert_eq!(style(60) as u32, 12);
                    assert_eq!(style(124) - style(60), 0.5);
                    last = value;
                }
            }
        }
    }
}
