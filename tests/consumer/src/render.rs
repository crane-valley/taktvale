use crate::layout::{ALBEDO, LOOK, Look, MARKED, SOLID, TEXTURED};
use anyhow::{Result, anyhow};
use taktvale_client::{
    Failure,
    d3d12::{Adapter, Config, Direct3d12, Options},
    frame::{Graph, Ledger, PassId, Plan, Scope, TextureInfo},
    gpu::*,
    kit::content,
};
use taktvale_view::gltf::{self, Image, Model, Pose};

include!(concat!(env!("OUT_DIR"), "/shaders.rs"));

const NIGHT: [f32; 4] = [0.012, 0.023, 0.046, 1.];
const CAPACITY: u64 = 64 << 20;
const MESH: u32 = 40;
const MODEL: u32 = gltf::VERTEX as u32;
const MARK: u32 = 24;

pub struct Draw<'a> {
    pub vertices: &'a [u8],
    pub image: usize,
    pub factor: [f32; 3],
    pub double_sided: bool,
}

#[derive(Default)]
pub struct Scene<'a> {
    pub clip: [[f32; 4]; 4],
    pub eye: [f32; 3],
    pub solid: &'a [u8],
    pub models: Vec<Draw<'a>>,
    pub overlay: &'a [u8],
}

pub fn draws(pose: &Pose, first: usize) -> impl Iterator<Item = Draw<'_>> {
    pose.parts().map(move |part| Draw {
        vertices: part.vertices,
        image: first + part.image,
        factor: part.factor,
        double_sided: part.double_sided,
    })
}

struct Kinds {
    solid: Pipeline,
    overlay: Pipeline,
    model: Pipeline,
    leaf: Pipeline,
}

pub struct Painter {
    info: SurfaceInfo,
    ledger: Ledger,
    plan: Plan,
    vertices: Buffer,
    images: Vec<Group>,
    kinds: Kinds,
}

fn plan<D: Device>(
    device: &mut D,
    surface: Surface,
    vertices: Buffer,
) -> Result<(Plan, PassId), Failure> {
    let info = device.surface(surface)?;
    let mut g = Graph::new();
    let upload = g.copies("scene", "vertices");
    let vertices = g.buffer("vertices", vertices);
    let vertices = g.write_buffer(upload, vertices);
    let pass = g.raster("scene", "scene");
    let window = g.surface("window", surface, info);
    g.color(pass, window, Load::Clear(NIGHT));
    let depth = g.transient("depth", TextureInfo::new(Format::D32Float, info.size));
    g.depth(pass, depth, 0, Load::Clear(0.));
    g.read_buffer(pass, vertices, Access::VERTEX);
    Ok((Plan::compile(g, device)?, pass))
}

fn images<D: Device>(
    device: &mut D,
    layout: GroupLayout,
    images: &[&Image],
) -> Result<Vec<Group>, Failure> {
    let mut loader = device.loader()?;
    for image in images {
        let uses = TextureUse::SAMPLED;
        let desc = TextureDesc::flat("albedo", Format::Rgba8Srgb, image.size, uses);
        content::texture(&mut loader, &desc, Access::SAMPLED_FRAGMENT, 1, |_, _| {
            &image.rgba
        })?;
    }
    let loaded = loader.finish()?;
    let mut groups = vec![];
    for texture in device.adopt(loaded)?.textures {
        groups.push(device.create_group(&GroupDesc {
            name: "albedo",
            layout,
            bound: &[Bound {
                register: 0,
                resource: Resource::Texture(TextureView::plain(texture)),
            }],
        })?)
    }
    Ok(groups)
}

fn kinds<D: Device>(
    device: &mut D,
    layout: GroupLayout,
    outputs: &Outputs,
) -> Result<Kinds, Failure> {
    let signature = device.create_signature(&SignatureDesc {
        name: "scene",
        groups: [Some(layout), None, None],
        data: LOOK,
    })?;
    let shader = |name| Shader {
        name,
        code: dxil(name),
        needs: ShaderFeatures::NONE,
    };
    let stream = |stride, attributes| {
        [VertexStream {
            stride,
            rate: Rate::Vertex,
            attributes,
        }]
    };
    let (mesh, model, mark) = (
        stream(MESH, &SOLID),
        stream(MODEL, &TEXTURED),
        stream(MARK, &MARKED),
    );
    let solid = PipelineDesc {
        name: "solid",
        signature,
        vertex: shader("solid_vertex"),
        fragment: Some(shader("solid_fragment")),
        streams: &mesh,
        topology: Topology::Triangles,
        cull: Cull::None,
        outputs,
        blends: &[None],
        depth: Some(DepthState {
            compare: Compare::GreaterEqual,
            write: true,
            bias: (0, 0.),
        }),
    };
    let model = PipelineDesc {
        name: "model",
        vertex: shader("textured_vertex"),
        fragment: Some(shader("textured_fragment")),
        streams: &model,
        cull: Cull::Back,
        ..solid
    };
    let made = device.create_pipelines(&[
        solid,
        PipelineDesc {
            name: "overlay",
            vertex: shader("overlay_vertex"),
            fragment: Some(shader("overlay_fragment")),
            streams: &mark,
            blends: &[Some(Blend {
                color: BlendOp::Add {
                    src: Factor::SrcAlpha,
                    dst: Factor::OneMinusSrcAlpha,
                },
                alpha: BlendOp::Add {
                    src: Factor::Zero,
                    dst: Factor::One,
                },
            })],
            depth: None,
            ..solid
        },
        model,
        PipelineDesc {
            name: "leaf",
            cull: Cull::None,
            ..model
        },
    ])?;
    Ok(Kinds {
        solid: made[0],
        overlay: made[1],
        model: made[2],
        leaf: made[3],
    })
}

impl Painter {
    pub fn new<D: Device>(
        device: &mut D,
        surface: Surface,
        models: &[&Image],
    ) -> Result<Self, Failure> {
        let vertices = device.create_buffer(&BufferDesc {
            name: "vertices",
            size: CAPACITY,
            uses: BufferUse::VERTEX | BufferUse::COPY_TARGET,
        })?;
        let mut ledger = Ledger::default();
        ledger.add_buffer(vertices);
        let (plan, pass) = plan(device, surface, vertices)?;
        let layout = device.create_group_layout(&GroupLayoutDesc {
            name: "albedo",
            slots: &ALBEDO.map(|(_, slot)| slot),
        })?;
        Ok(Self {
            info: device.surface(surface)?,
            ledger,
            vertices,
            images: images(device, layout, models)?,
            kinds: kinds(device, layout, plan.outputs(pass))?,
            plan,
        })
    }

    pub fn draw<D: Device>(
        &mut self,
        device: &mut D,
        surface: Surface,
        scene: &Scene,
    ) -> Result<Acquired, Failure> {
        let info = device.surface(surface)?;
        if info != self.info {
            let (plan, _) = plan(device, surface, self.vertices)?;
            std::mem::replace(&mut self.plan, plan).destroy(device)?;
            self.info = info
        }
        let mut stream = scene.solid.to_vec();
        for model in &scene.models {
            stream.extend_from_slice(model.vertices)
        }
        stream.extend_from_slice(scene.overlay);
        if stream.len() as u64 > CAPACITY {
            return Err("the scene has too many vertices".into());
        }
        let [x, y, z] = scene.eye;
        let look = |[r, g, b]: [f32; 3]| -> Vec<u8> {
            let look = Look {
                clip: scene.clip,
                eye: [x, y, z, 0.],
                tint: [r, g, b, 0.],
                size: [info.size[0] as f32, info.size[1] as f32, 0., 0.],
            };
            let rows = look.rows();
            rows.iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect()
        };

        let frame = self.plan.frame();
        let run = self.plan.start(&mut self.ledger, device.record()?, frame)?;
        let (kinds, images, vertices) = (&self.kinds, &self.images, self.vertices);
        let mut done = vec![];
        for part in run.parts(&[])? {
            done.push(part.record(|_, scope| {
                match scope {
                    Scope::Copies(c) if !stream.is_empty() => c.write_buffer(vertices, 0, &stream),
                    Scope::Raster(r) => {
                        let mut at = 0;
                        let mut fill = |r: &mut _, bytes: &[u8], stride| {
                            let count = bytes.len() as u32 / stride;
                            if count > 0 {
                                Raster::vertices(r, 0, vertices, at);
                                Raster::draw(r, 0..count, 0..1)
                            }
                            at += bytes.len() as u64
                        };
                        r.pipeline(kinds.solid);
                        r.data(&look([1.; 3]));
                        fill(r, scene.solid, MESH);
                        for model in &scene.models {
                            r.pipeline(if model.double_sided {
                                kinds.leaf
                            } else {
                                kinds.model
                            });
                            r.group(0, images[model.image]);
                            r.data(&look(model.factor));
                            fill(r, model.vertices, MODEL)
                        }
                        r.pipeline(kinds.overlay);
                        r.data(&look([1.; 3]));
                        fill(r, scene.overlay, MARK)
                    }
                    _ => {}
                }
                Ok(())
            })?)
        }
        Ok(run.submit(done)?.surface.unwrap_or(Acquired::Skip))
    }
}

pub fn device(adapter: Adapter) -> Result<Direct3d12, Failure> {
    let options = Options {
        adapter,
        ..Options::default()
    };
    Ok(Direct3d12::open(Config {
        options,
        ..Config::default()
    })?)
}

pub struct Easel {
    device: Direct3d12,
    surface: Surface,
    painter: Painter,
}

impl Easel {
    pub fn new(size: [u32; 2], adapter: Adapter, images: &[&Image]) -> Result<Self> {
        let open = || -> Result<_, Failure> {
            let mut device = device(adapter)?;
            let surface = device.create_offscreen(Format::Rgba8Srgb, size)?;
            let painter = Painter::new(&mut device, surface, images)?;
            Ok(Self {
                device,
                surface,
                painter,
            })
        };
        open().map_err(|e| anyhow!(e))
    }
    pub fn capture(&mut self, scene: &Scene) -> Result<Vec<u8>> {
        let drawn = self.painter.draw(&mut self.device, self.surface, scene);
        drawn.map_err(|e| anyhow!(e))?;
        Ok(self.device.shown(self.surface)?)
    }
}

pub fn all_images<'a>(models: impl IntoIterator<Item = &'a Model>) -> Vec<&'a Image> {
    models.into_iter().flat_map(|m| m.images()).collect()
}
