use crate::{
    look::Look,
    math::V,
    mesh::{self, Lamp},
    rig::Book,
    wind::Volume,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{result::Result, sync::Arc};
use taktvale_client::{
    Failure,
    d3d12::{Config, Direct3d12, Options, Validation},
    frame::{Ledger, Scope},
    gpu::{self as api, *},
    kit::{self, content},
};

mod easel;
mod frame;
mod layout;
mod light;
mod plan;
mod scene;
pub use easel::Easel;
pub use frame::{Frame, Mode};
use layout::{Caster, Extent, Named};
use plan::{Course, Maps, Streams, course};
use scene::{Ground, Held, Shapes, Still};
pub use scene::{Land, Model, Page, Patch, Plant};

include!(concat!(env!("OUT_DIR"), "/shaders.rs"));

pub const W: u32 = 1280;
pub const H: u32 = 720;

const SHADERS: [&str; 11] = [
    "sun_vertex",
    "lamp_vertex",
    "world_vertex",
    "world_fragment",
    "puff_vertex",
    "puff_fragment",
    "overlay_vertex",
    "overlay_fragment",
    "shown_vertex",
    "shown_fragment",
    "articulate",
];
// The sky and glows with a halo of their own let the light through.
const LIGHT_PASSES: [f32; 4] = [20., 25., 27., 27.];
const LAMP_PASSES: [f32; 4] = [20., 25., 27., crate::mesh::GLOW];
// Direct3D 12 promises no larger resource on a GPU with little memory of its own.
const LARGEST: usize = 128 << 20;
const PAGE: usize = LARGEST - LARGEST % (3 * layout::VERTEX as usize);

struct Kinds {
    sun: Pipeline,
    lamp: Pipeline,
    world: Pipeline,
    puffs: Pipeline,
    overlay: Pipeline,
    shown: Option<Pipeline>,
    pose: ComputePipeline,
}
struct Layouts {
    globals: GroupLayout,
    shadows: GroupLayout,
    rig: GroupLayout,
    scene: GroupLayout,
}
#[derive(Clone, Copy)]
struct Groups {
    globals: Group,
    shadows: Group,
    rig: Group,
    scene: Option<Group>,
}
type Vertices = (Buffer, u32);

pub struct Gpu {
    info: SurfaceInfo,
    ledger: Ledger,
    streams: Streams,
    maps: Maps,
    course: Option<Course>,
    fits: bool,
    layouts: Layouts,
    groups: Groups,
    kinds: Kinds,
    book: Book,
    parts: Buffer,
    here: Buffer,
    landscape: Vec<Ground>,
    shapes: Shapes,
    pages: Vec<Held>,
    fixtures: Vec<Lamp>,
    air: Volume,
    air_sent: bool,
    still_lamp: Option<([f32; 3], f32)>,
    uploads: [u64; 2],
}

pub fn options(look: Look) -> Config {
    let validation = if look.debug {
        Validation::Debug
    } else {
        Validation::Off
    };
    Config {
        options: Options {
            validation,
            ..Options::default()
        },
        ..Config::default()
    }
}

pub fn adapter(device: &Direct3d12) -> anyhow::Result<Value> {
    let it = device.identity()?;
    Ok(
        json!({"backend": "D3D12", "name": it.name, "driver": "DXGI", "version": it.driver,
        "validation": format!("{:?}", it.validation), "device": it.device, "vendor": it.vendor}),
    )
}

pub fn shaders() -> String {
    let mut all = Sha256::new();
    SHADERS.iter().for_each(|name| all.update(dxil(name)));
    format!("{:x}", all.finalize())
}

fn vertices(bytes: &[u8]) -> u32 {
    (bytes.len() / layout::VERTEX as usize) as u32
}

fn load<D: Device>(
    device: &mut D,
    all: &[(&str, BufferUse, Access, &[u8])],
) -> Result<Vec<Buffer>, Failure> {
    let mut loader = device.loader()?;
    for (name, uses, after, bytes) in all {
        content::buffer(&mut loader, name, *uses, *after, bytes)?;
    }
    let loaded = loader.finish()?;
    Ok(device.adopt(loaded)?.buffers)
}

fn group_layout(device: &mut impl Device, name: &str, slots: &[Named]) -> api::Result<GroupLayout> {
    let slots: Vec<Slot> = slots.iter().map(|s| s.1).collect();
    device.create_group_layout(&GroupLayoutDesc {
        name,
        slots: &slots,
    })
}

fn kinds<D: Device>(device: &mut D, layouts: &Layouts, course: &Course) -> Result<Kinds, Failure> {
    let mut signature =
        |name, groups, data| device.create_signature(&SignatureDesc { name, groups, data });
    let globals = Some(layouts.globals);
    let sun = signature("sun", [globals, None, None], layout::CASTER)?;
    let lamp = signature("lamp", [None; GROUPS], layout::CASTER)?;
    let both = [globals, Some(layouts.shadows), None];
    let world = signature("world", both, DrawData::None)?;
    let overlay = signature("overlay", [None; GROUPS], layout::EXTENT)?;
    let rig = signature("rig", [Some(layouts.rig), None, None], DrawData::None)?;
    let scene = signature("scene", [Some(layouts.scene), None, None], DrawData::None)?;

    let shader = |name| Shader {
        name,
        code: dxil(name),
        needs: ShaderFeatures::NONE,
    };
    let stream = |stride, attributes| VertexStream {
        stride,
        rate: Rate::Vertex,
        attributes,
    };
    let places = |attributes| VertexStream {
        stride: layout::PLACE,
        rate: Rate::Instance,
        attributes,
    };
    let casting = [
        stream(layout::VERTEX, &layout::CASTING),
        places(&layout::PLACING),
    ];
    let drawn = [
        stream(layout::VERTEX, &layout::DRAWN),
        places(&layout::PLACED),
    ];
    let marked = [stream(layout::MARK, &layout::MARKED)];
    let nearer = |write, bias| {
        Some(DepthState {
            compare: Compare::GreaterEqual,
            write,
            bias,
        })
    };
    let (plan, passes) = (&course.plan, &course.passes);
    let caster = PipelineDesc {
        name: "sun",
        signature: sun,
        vertex: shader("sun_vertex"),
        fragment: None,
        streams: &casting,
        topology: Topology::Triangles,
        cull: Cull::None,
        outputs: plan.outputs(passes.sun),
        blends: &[],
        depth: nearer(true, (-2, -1.5)),
    };
    let painted = PipelineDesc {
        name: "world",
        signature: world,
        vertex: shader("world_vertex"),
        fragment: Some(shader("world_fragment")),
        streams: &drawn,
        outputs: plan.outputs(passes.world),
        blends: &[None],
        depth: nearer(true, (0, 0.)),
        ..caster
    };
    let over = BlendOp::Add {
        src: Factor::SrcAlpha,
        dst: Factor::OneMinusSrcAlpha,
    };
    let keep = BlendOp::Add {
        src: Factor::Zero,
        dst: Factor::One,
    };
    let blended = [Some(Blend {
        color: over,
        alpha: keep,
    })];
    let made = device.create_pipelines(&[
        caster,
        PipelineDesc {
            name: "lamp",
            signature: lamp,
            vertex: shader("lamp_vertex"),
            outputs: plan.outputs(passes.live[0]),
            ..caster
        },
        painted,
        PipelineDesc {
            name: "overlay",
            signature: overlay,
            vertex: shader("overlay_vertex"),
            fragment: Some(shader("overlay_fragment")),
            streams: &marked,
            blends: &blended,
            depth: None,
            ..painted
        },
        PipelineDesc {
            name: "puffs",
            vertex: shader("puff_vertex"),
            fragment: Some(shader("puff_fragment")),
            streams: &drawn[..1],
            blends: &blended,
            depth: nearer(false, (0, 0.)),
            ..painted
        },
    ])?;
    let shown = passes.window.map(|pass| PipelineDesc {
        name: "shown",
        signature: scene,
        vertex: shader("shown_vertex"),
        fragment: Some(shader("shown_fragment")),
        streams: &[],
        outputs: plan.outputs(pass),
        depth: None,
        ..painted
    });
    let shown = device.create_pipelines(shown.as_slice())?;
    let pose = device.create_compute_pipelines(&[ComputePipelineDesc {
        name: "articulate",
        signature: rig,
        shader: shader("articulate"),
        group_size: layout::TILE,
    }])?;
    Ok(Kinds {
        sun: made[0],
        lamp: made[1],
        world: made[2],
        overlay: made[3],
        puffs: made[4],
        shown: shown.first().copied(),
        pose: pose[0],
    })
}

fn whole((buffer, size): (Buffer, u64)) -> BufferRange {
    BufferRange {
        buffer,
        offset: 0,
        size,
    }
}

fn rig_group<D: Device>(
    device: &mut D,
    layouts: &Layouts,
    streams: &Streams,
    parts: (Buffer, u64),
) -> api::Result<Group> {
    let bound = |register, resource| Bound { register, resource };
    let storage = |register, range| bound(register, Resource::Storage(whole(range)));
    device.create_group(&GroupDesc {
        name: "rig",
        layout: layouts.rig,
        bound: &[
            storage(0, parts),
            storage(1, streams.joints.whole()),
            storage(2, streams.tiles.whole()),
            bound(0, Resource::StorageWrite(whole(streams.posed.whole()))),
        ],
    })
}

fn groups<D: Device>(
    device: &mut D,
    layouts: &Layouts,
    streams: &Streams,
    maps: &Maps,
    parts: (Buffer, u64),
    course: &Course,
) -> api::Result<Groups> {
    let bound = |register, resource| Bound { register, resource };
    let texture = |register, view| bound(register, Resource::Texture(view));
    Ok(Groups {
        globals: device.create_group(&GroupDesc {
            name: "globals",
            layout: layouts.globals,
            bound: &[
                bound(0, Resource::Constant(whole(streams.globals.whole()))),
                texture(0, TextureView::full(maps.air, &plan::AIR)),
            ],
        })?,
        shadows: device.create_group(&GroupDesc {
            name: "shadows",
            layout: layouts.shadows,
            bound: &[
                texture(0, TextureView::plain(course.sun_map)),
                texture(1, TextureView::full(maps.live.0, &maps.live.1)),
            ],
        })?,
        rig: rig_group(device, layouts, streams, parts)?,
        scene: match course.scene {
            Some(scene) => Some(device.create_group(&GroupDesc {
                name: "scene",
                layout: layouts.scene,
                bound: &[texture(0, TextureView::plain(scene))],
            })?),
            None => None,
        },
    })
}

fn fill(raster: &mut impl Raster, all: &[Vertices]) {
    for &(buffer, count) in all.iter().filter(|v| v.1 > 0) {
        raster.vertices(0, buffer, 0);
        raster.draw(0..count, 0..1)
    }
}

fn bytes(rows: &[[f32; 4]]) -> Vec<u8> {
    rows.iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}

impl Gpu {
    pub fn new<D: Device>(
        device: &mut D,
        surface: Surface,
        land: &Land,
        look: Look,
    ) -> Result<Self, Failure> {
        let mut book = Book::travellers()?;
        for rig in &land.rigs {
            book.add(rig)?
        }
        let mut here = vec![];
        Plant::HERE.write(&mut here);
        let mut shapes = vec![];
        let spans = land.models.iter().map(|model| {
            [&model.near, &model.far].map(|mesh| {
                let first = vertices(&shapes);
                shapes.extend(&mesh.data);
                first..vertices(&shapes)
            })
        });
        let spans = spans.collect();
        let drawn = |name, bytes| (name, BufferUse::VERTEX, Access::VERTEX, bytes);
        let parts = (BufferUse::STORAGE, Access::STORAGE_COMPUTE);
        let mut kept = vec![
            ("parts", parts.0, parts.1, &book.bytes[..]),
            drawn("here", &here[..]),
        ];
        let patches = land.patches.iter().map(|p| (p.centre, p.radius, &p.data));
        let grounds: Vec<_> = patches
            .chain([(V::default(), f32::INFINITY, &land.mesh.data)])
            .flat_map(|(centre, radius, data)| {
                data.chunks(PAGE).map(move |bytes| (centre, radius, bytes))
            })
            .collect();
        kept.extend(grounds.iter().map(|g| drawn("landscape", g.2)));
        if !shapes.is_empty() {
            kept.push(drawn("plants", &shapes))
        }
        let made = load(device, &kept)?;
        let mut ledger = Ledger::default();
        let streams = Streams::new(device, &mut ledger)?;
        let maps = Maps::new(device, &mut ledger, look.lamp_side())?;
        let course = course(device, &streams, &maps, surface, look)?;
        let layouts = Layouts {
            globals: group_layout(device, "globals", &layout::GLOBALS)?,
            shadows: group_layout(device, "shadows", &layout::SHADOWS)?,
            rig: group_layout(device, "rig", &layout::RIG)?,
            scene: group_layout(device, "scene", &layout::SCENE)?,
        };
        let parts = (made[0], book.bytes.len() as u64);
        let groups = groups(device, &layouts, &streams, &maps, parts, &course)?;
        let kinds = kinds(device, &layouts, &course)?;
        Ok(Self {
            info: device.surface(surface)?,
            ledger,
            streams,
            maps,
            course: Some(course),
            fits: true,
            layouts,
            groups,
            kinds,
            book,
            parts: made[0],
            here: made[1],
            landscape: grounds
                .iter()
                .zip(&made[2..])
                .map(|(&(centre, radius, bytes), &buffer)| Ground {
                    centre,
                    radius,
                    mesh: (buffer, vertices(bytes)),
                })
                .collect(),
            shapes: Shapes {
                buffer: made.last().copied().filter(|_| !shapes.is_empty()),
                spans,
            },
            pages: vec![],
            fixtures: land.mesh.lights.clone(),
            air: Volume::default(),
            air_sent: false,
            still_lamp: None,
            uploads: [0; 2],
        })
    }

    pub fn geometry(&self) -> Value {
        let pages = self.pages.iter().map(|held| held.page.data.len());
        let pages: usize = pages.sum();
        let landscape: u32 = self.landscape.iter().map(|g| g.mesh.1).sum();
        json!({"landscape_bytes": landscape * layout::VERTEX, "page_bytes": pages,
            "page_uploads": self.uploads[0], "wind_uploads": self.uploads[1],
            "rig_bytes": self.book.bytes.len()})
    }

    fn hold<D: Device>(&mut self, device: &mut D, wanted: &[Arc<Page>]) -> Result<(), Failure> {
        let held = self.pages.iter().map(|h| &h.page);
        if held.len() == wanted.len() && held.zip(wanted).all(|(a, b)| Arc::ptr_eq(a, b)) {
            return Ok(());
        }
        self.still_lamp = None;
        let mut old = std::mem::take(&mut self.pages);
        let new: Vec<_> = wanted
            .iter()
            .map(|page| {
                let at = old.iter().position(|h| Arc::ptr_eq(&h.page, page));
                at.map(|i| old.swap_remove(i)).ok_or_else(|| page.planted())
            })
            .collect();
        for held in old {
            let ground = held.ground.map(|v| v.0);
            for buffer in ground.into_iter().chain(held.plants.map(|p| p.0)) {
                device.destroy_buffer(buffer)?
            }
        }
        let mut sent = vec![];
        for (held, page) in new.iter().zip(wanted) {
            if let Err((plants, _)) = held {
                for (name, bytes) in [("page", &page.data), ("places", plants)] {
                    if !bytes.is_empty() {
                        sent.push((name, BufferUse::VERTEX, Access::VERTEX, &bytes[..]))
                    }
                }
            }
        }
        let made = if sent.is_empty() {
            vec![]
        } else {
            self.uploads[0] += 1;
            load(device, &sent)?
        };
        let mut made = made.into_iter();
        for (held, page) in new.into_iter().zip(wanted) {
            self.pages.push(held.unwrap_or_else(|(plants, spans)| {
                Held {
                    ground: (!page.data.is_empty())
                        .then(|| made.next())
                        .flatten()
                        .map(|buffer| (buffer, vertices(&page.data))),
                    plants: (!plants.is_empty())
                        .then(|| made.next())
                        .flatten()
                        .map(|buffer| (buffer, spans)),
                    page: page.clone(),
                }
            }))
        }
        Ok(())
    }

    fn renew<D: Device>(
        &mut self,
        device: &mut D,
        surface: Surface,
        look: Look,
    ) -> Result<(), Failure> {
        self.fits = false;
        if let Some(old) = self.course.take() {
            old.plan.destroy(device)?
        }
        let course = course(device, &self.streams, &self.maps, surface, look)?;
        let groups = groups(
            device,
            &self.layouts,
            &self.streams,
            &self.maps,
            (self.parts, self.book.bytes.len() as u64),
            self.course.insert(course),
        )?;
        let old = std::mem::replace(&mut self.groups, groups);
        let old = [
            Some(old.globals),
            Some(old.shadows),
            Some(old.rig),
            old.scene,
        ];
        for group in old.into_iter().flatten() {
            device.destroy_group(group)?
        }
        self.info = device.surface(surface)?;
        self.fits = true;
        Ok(())
    }

    pub fn draw<D: Device>(
        &mut self,
        device: &mut D,
        surface: Surface,
        f: &Frame,
    ) -> Result<Acquired, Failure> {
        let look = f.look;
        let size = device.surface(surface)?.size;
        self.hold(device, f.pages)?;
        if self
            .air
            .refresh(look.wind, f.seconds, f.focus, &f.moving.gusts)
        {
            self.air_sent = false
        }
        let batch = self.book.batch(f.moving, &self.air)?;

        let mut lamps = self.fixtures.clone();
        f.pages.iter().for_each(|page| lamps.extend(&page.lamps));
        lamps.extend(&f.moving.lights);
        let far = |l: &Lamp| (l.at - f.focus).length();
        lamps.sort_by(|a, b| far(a).total_cmp(&far(b)));
        let lamp = lamps.first().filter(|l| light::radiance(l) != [0.; 3]);
        let casts = look.lamp_side() > 0 && lamp.is_some();
        let still_lamp = lamp.map(|l| (l.at.array(), l.radius));
        let new_still = casts && self.still_lamp != still_lamp;

        let settings = f.menu.map(|menu| menu.overlay(size));
        let (marks, extent) = match &settings {
            Some(marks) => (&marks[..], size),
            None => (f.overlay, [W, H]),
        };
        let extent = extent.map(|v| v as f32);
        let extent = bytes(
            &Extent {
                size: [extent[0], extent[1], 0., 0.],
            }
            .rows(),
        );
        let globals = light::globals(
            f,
            &light::Lit {
                size,
                lamps: &lamps,
                casts,
                air: self.air.origin_cell(),
            },
        );
        let globals = bytes(&globals.rows());
        let puffs = mesh::billboards(&mut f.moving.puffs.clone(), f.lens);
        let actors = &f.moving.data[..];
        let posed = batch.vertices as usize * layout::VERTEX as usize;

        if !self.fits || device.surface(surface)? != self.info {
            self.renew(device, surface, look)?
        }
        let course = self.course.as_mut().ok_or("The window has no plan")?;
        // An error on the way leaves this, and the next draw makes all anew.
        self.fits = false;
        let (s, b) = (&mut self.streams, course.blobs);
        let mut posing = false;
        for (stream, blob, bytes) in [
            (&mut s.joints, b.joints, batch.poses.len()),
            (&mut s.tiles, b.tiles, batch.tiles.len()),
            (&mut s.posed, b.posed, posed),
            (&mut s.actors, b.actors, actors.len()),
            (&mut s.puffs, b.puffs, puffs.len()),
            (&mut s.marks, b.marks, marks.len()),
        ] {
            if stream.fit(device, &mut self.ledger, bytes)? {
                course.plan.replace_buffer(blob, stream.buffer)?;
                posing |= [b.joints, b.tiles, b.posed].contains(&blob)
            }
        }
        if posing {
            let parts = (self.parts, self.book.bytes.len() as u64);
            let rig = rig_group(device, &self.layouts, s, parts)?;
            device.destroy_group(std::mem::replace(&mut self.groups.rig, rig))?
        }
        self.fits = true;

        let s = &self.streams;
        let still = Still::new(
            self.here,
            &self.landscape,
            &self.shapes,
            &self.pages,
            f.focus,
        );
        let moving = [
            (s.actors.buffer, vertices(actors)),
            (s.posed.buffer, batch.vertices),
        ];
        let caster = |clip, skipped| bytes(&Caster { clip, skipped }.rows());
        let sun = light::sun(look, f.focus);
        let faces: [_; 6] =
            std::array::from_fn(|i| lamp.map_or([[0.; 4]; 4], |l| light::face(l, i)));

        let p = &course.passes;
        let mut frame = course.plan.frame();
        frame.enable(p.air, !self.air_sent);
        frame.enable(p.pose, batch.vertices > 0);
        frame.enable(p.settle, casts);
        for i in 0..6 {
            frame.enable(p.still[i], new_still);
            frame.enable(p.live[i], casts && moving.iter().any(|v| v.1 > 0))
        }
        let (k, groups, air, maps) = (&self.kinds, self.groups, &self.air, &self.maps);
        let run = course
            .plan
            .start(&mut self.ledger, device.record()?, frame)?;
        let mut done = vec![];
        for part in run.parts(&[])? {
            done.push(part.record(|pass, scope| {
                match scope {
                    Scope::Copies(c) if pass == p.upload => {
                        for (stream, bytes) in [
                            (&s.globals, &globals[..]),
                            (&s.joints, &batch.poses),
                            (&s.tiles, &batch.tiles),
                            (&s.actors, actors),
                            (&s.puffs, &puffs),
                            (&s.marks, marks),
                        ] {
                            if !bytes.is_empty() {
                                c.write_buffer(stream.buffer, 0, bytes)
                            }
                        }
                    }
                    Scope::Copies(c) if pass == p.air => {
                        let [w, h] = plan::AIR.size;
                        let slices = air.data.chunks((w * h) as usize);
                        for (layer, slice) in (0..).zip(slices) {
                            let to = TexturePart {
                                layer,
                                ..TexturePart::whole(maps.air)
                            };
                            c.write_texture(to, [w, h], w * 4, slice.as_flattened())
                        }
                    }
                    Scope::Copies(c) => {
                        for layer in 0..6 {
                            let part = |texture| TexturePart {
                                layer,
                                ..TexturePart::whole(texture)
                            };
                            c.copy_texture(part(maps.still.0), part(maps.live.0), maps.live.1.size)
                        }
                    }
                    Scope::Compute(c) => {
                        c.pipeline(k.pose);
                        c.group(0, groups.rig);
                        c.dispatch([(batch.tiles.len() / 4) as u32, 1, 1])
                    }
                    Scope::Raster(r) if pass == p.sun => {
                        r.pipeline(k.sun);
                        r.group(0, groups.globals);
                        r.data(&caster(sun, LIGHT_PASSES));
                        still.fill(r, &sun, false);
                        fill(r, &moving)
                    }
                    Scope::Raster(r) if pass == p.world => {
                        r.pipeline(k.world);
                        r.group(0, groups.globals);
                        r.group(1, groups.shadows);
                        still.fill(r, &light::eye(&f.lens), false);
                        fill(r, &moving);
                        r.pipeline(k.puffs);
                        r.group(0, groups.globals);
                        r.group(1, groups.shadows);
                        fill(r, &[(s.puffs.buffer, vertices(&puffs))]);
                        r.pipeline(k.overlay);
                        r.data(&extent);
                        let count = marks.len() / layout::MARK as usize;
                        fill(r, &[(s.marks.buffer, count as u32)])
                    }
                    Scope::Raster(r) if Some(pass) == p.window => {
                        if let (Some(shown), Some(scene)) = (k.shown, groups.scene) {
                            r.pipeline(shown);
                            r.group(0, scene);
                            r.draw(0..3, 0..1)
                        }
                    }
                    Scope::Raster(r) => {
                        r.pipeline(k.lamp);
                        let at = |all: &[_; 6]| all.iter().position(|&f| f == pass);
                        if let Some(face) = at(&p.still) {
                            r.data(&caster(faces[face], LAMP_PASSES));
                            still.fill(r, &faces[face], true)
                        } else if let Some(face) = at(&p.live) {
                            r.data(&caster(faces[face], LAMP_PASSES));
                            r.vertices(1, self.here, 0);
                            fill(r, &moving)
                        }
                    }
                    Scope::External(..) => {}
                }
                Ok(())
            })?)
        }
        let shown = run.submit(done)?.surface.unwrap_or(Acquired::Skip);
        if !self.air_sent {
            self.uploads[1] += 1
        }
        self.air_sent = true;
        if casts {
            self.still_lamp = still_lamp
        }
        Ok(shown)
    }
}
