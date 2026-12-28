mod attachments;
mod copies;
mod draws;
mod features;
mod order;
mod outside;
mod shaders;
mod window;
mod written;

pub use outside::{Draws, Foreign, Things, run_outside};
pub use shaders::Shaders;
pub use window::{Act, Stage};

use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};
use taktvale_gpu::*;

pub const SIZE: [u32; 2] = [64; 2];
const COLOR: Format = Format::Rgba8Unorm;
const GREATEST: Access = Access::COPY_SOURCE;

pub struct Bench<'a, D: Device> {
    pub shaders: Shaders,
    pub open: Box<dyn Fn() -> Result<D> + 'a>,
    pub surface: fn(&mut D, Format, [u32; 2]) -> Result<Surface>,
    pub shown: fn(&mut D, Surface) -> Result<Vec<u8>>,
    pub quiet: fn(&D) -> Result<()>,
    /// A real window. Only the cases of `run_in_window` need it.
    pub window: Option<Stage<'a, D>>,
}

struct Bed<'b, D: Device> {
    d: D,
    bench: &'b Bench<'b, D>,
    cannot: Option<String>,
}

type Case<D> = (&'static str, fn(&mut Bed<D>));

pub fn run<D: Device>(bench: &Bench<D>) -> Vec<String> {
    let all = [
        draws::cases(),
        attachments::cases(),
        copies::cases(),
        written::cases(),
        features::cases(),
        order::cases(),
    ];
    play_all(bench, all.concat())
}

pub fn run_in_window<D: Device>(bench: &Bench<D>) -> Vec<String> {
    play_all(bench, window::cases())
}

fn play_all<D: Device>(bench: &Bench<D>, all: Vec<Case<D>>) -> Vec<String> {
    let faults = all
        .into_iter()
        .map(|(name, case)| play_one(bench, name, case));
    faults.flatten().collect()
}

fn play_one<D: Device>(
    bench: &Bench<D>,
    name: &str,
    case: impl FnOnce(&mut Bed<D>),
) -> Option<String> {
    let only = std::env::var("CASE").ok();
    if only.is_some_and(|o| !name.contains(o.as_str())) {
        return None;
    }
    let mut bed = Bed {
        d: (bench.open)().unwrap(),
        bench,
        cannot: None,
    };
    let played = catch_unwind(AssertUnwindSafe(|| {
        case(&mut bed);
        bed.d.wait_idle().unwrap()
    }));
    let mut why: Vec<String> = played.err().map(said).into_iter().collect();
    why.extend((bench.quiet)(&bed.d).err().map(|e| e.to_string()));
    match &bed.cannot {
        _ if !why.is_empty() => println!("{name}: FAILED"),
        Some(cannot) => println!("{name}: the device cannot, {cannot}"),
        None => println!("{name}: ok"),
    }
    (!why.is_empty()).then(|| format!("{name}: {}", why.join("\n")))
}

fn said(panic: Box<dyn Any + Send>) -> String {
    let text = panic.downcast_ref::<String>().cloned();
    let text = text.or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
    text.unwrap_or_default()
}

macro_rules! play {
    ($bed:expr, |$c:ident| $body:expr) => {{
        let recording = $bed.d.record().unwrap();
        #[allow(unused_mut)]
        let mut $c = recording.commands().unwrap();
        let done = $body.finish();
        let submission = recording.submit([done]).unwrap();
        $bed.d.wait(submission).unwrap();
        submission
    }};
}
pub(crate) use play;

#[derive(Clone)]
struct Look<'a> {
    vertex: &'a str,
    fragment: &'a str,
    signature: Signature,
    streams: &'a [VertexStream<'a>],
    cull: Cull,
    outputs: Outputs,
    blend: Option<Blend>,
    depth: Option<DepthState>,
}
impl<'a> Look<'a> {
    fn new(vertex: &'a str, fragment: &'a str, signature: Signature, outputs: Outputs) -> Self {
        Self {
            vertex,
            fragment,
            signature,
            streams: &[],
            cull: Cull::None,
            outputs,
            blend: None,
            depth: None,
        }
    }
}

fn outputs(colors: &[Format], depth: Option<Format>) -> Outputs {
    Outputs {
        colors: colors.to_vec(),
        depth,
        samples: 1,
        inputs: vec![],
    }
}
fn change(texture: Texture, before: Access, after: Access) -> Barrier {
    Barrier::Texture {
        texture,
        mips: (0, 1),
        layers: (0, 1),
        before,
        after,
    }
}
fn change_buffer(buffer: Buffer, before: Access, after: Access) -> Barrier {
    Barrier::Buffer {
        buffer,
        before,
        after,
    }
}
fn view(texture: Texture) -> ColorView {
    ColorView::Texture {
        texture,
        mip: 0,
        layer: 0,
    }
}
fn cleared(c: [f32; 4]) -> ColorOps {
    ColorOps {
        load: Load::Clear(c),
        store: Store::Keep,
    }
}
const BLACK: [ColorOps; 1] = [ColorOps {
    load: Load::Clear([0.; 4]),
    store: Store::Keep,
}];
const KEEP: [ColorOps; 1] = [ColorOps {
    load: Load::Keep,
    store: Store::Keep,
}];
fn pass(target: Target, colors: &[ColorOps]) -> PassDesc<'_> {
    PassDesc {
        name: "conformance",
        target,
        colors,
        depth: None,
        area: None,
        timer: None,
    }
}
fn columns(from: u32, to: u32) -> Rect {
    Rect {
        x: from * 16,
        y: 0,
        w: (to - from) * 16,
        h: SIZE[1],
    }
}
fn pixel(bytes: &[u8], x: usize, y: usize) -> [u8; 4] {
    bytes[(y * SIZE[0] as usize + x) * 4..][..4]
        .try_into()
        .unwrap()
}
fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2)
}
fn bytes_of(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}
fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|w| w.to_le_bytes()).collect()
}
fn half(bits: [u8; 2]) -> f32 {
    let bits = u16::from_le_bytes(bits) as i32;
    let (exponent, fraction) = (bits >> 10 & 31, (bits & 1023) as f32 / 1024.);
    let sign = if bits < 0x8000 { 1. } else { -1. };
    sign * match exponent {
        0 => fraction * 2f32.powi(-14),
        _ => (1. + fraction) * 2f32.powi(exponent - 15),
    }
}

impl<D: Device> Bed<'_, D> {
    fn code(&self, entry: &str, stage: Stages) -> Rc<[u8]> {
        self.bench.shaders.code(entry, stage)
    }
    fn texture(&mut self, format: Format, uses: TextureUse) -> Texture {
        let desc = TextureDesc::flat("picture", format, SIZE, uses);
        self.d.create_texture(&desc).unwrap()
    }
    fn picture(&mut self) -> Texture {
        self.texture(COLOR, TextureUse::COLOR | TextureUse::COPY_SOURCE)
    }
    fn depth_format(&self) -> Format {
        let has = |f: &Format| self.d.support().formats.allows(*f, FormatUse::DEPTH);
        let mut known = [Format::D32Float, Format::D24Unorm].into_iter();
        known.find(has).unwrap()
    }
    fn target(&mut self, color: Texture, depth: Option<Texture>) -> Target {
        self.d
            .create_target(&TargetDesc {
                name: "target",
                colors: &[view(color)],
                resolves: &[],
                depth: depth.map(|texture| DepthView { texture, layer: 0 }),
                inputs: &[],
            })
            .unwrap()
    }
    fn layout(&mut self, slots: &[Slot]) -> GroupLayout {
        let name = "layout";
        self.d
            .create_group_layout(&GroupLayoutDesc { name, slots })
            .unwrap()
    }
    fn group(&mut self, layout: GroupLayout, bound: &[(u8, Resource)]) -> Group {
        let bound: Vec<Bound> = bound
            .iter()
            .map(|&(register, resource)| Bound { register, resource })
            .collect();
        self.d
            .create_group(&GroupDesc {
                name: "group",
                layout,
                bound: &bound,
            })
            .unwrap()
    }
    fn signature(&mut self, groups: [Option<GroupLayout>; GROUPS], data: DrawData) -> Signature {
        let name = "signature";
        self.d
            .create_signature(&SignatureDesc { name, groups, data })
            .unwrap()
    }
    fn bare(&mut self) -> Signature {
        self.signature([None; GROUPS], DrawData::None)
    }
    fn try_pipeline(&mut self, look: &Look) -> Result<Pipeline> {
        let (v, f) = (
            self.code(look.vertex, Stages::VERTEX),
            self.code(look.fragment, Stages::FRAGMENT),
        );
        let made = self.d.create_pipelines(&[PipelineDesc {
            name: look.fragment,
            signature: look.signature,
            vertex: Shader {
                name: look.vertex,
                code: &v,
                needs: ShaderFeatures::NONE,
            },
            fragment: Some(Shader {
                name: look.fragment,
                code: &f,
                needs: ShaderFeatures::NONE,
            }),
            streams: look.streams,
            topology: Topology::Triangles,
            cull: look.cull,
            outputs: &look.outputs,
            blends: &vec![look.blend; look.outputs.colors.len()],
            depth: look.depth,
        }])?;
        Ok(made[0])
    }
    fn pipeline(&mut self, look: &Look) -> Pipeline {
        self.try_pipeline(look).unwrap()
    }
    fn blank_buffer(&mut self, size: u64, uses: BufferUse) -> Buffer {
        let name = "buffer";
        self.d
            .create_buffer(&BufferDesc { name, size, uses })
            .unwrap()
    }
    fn buffer(&mut self, uses: BufferUse, after: Access, bytes: &[u8]) -> Buffer {
        let mut loader = self.d.loader().unwrap();
        let desc = BufferDesc {
            name: "loaded",
            size: bytes.len() as u64,
            uses: uses | BufferUse::COPY_TARGET,
        };
        let new = loader.create_buffer(&desc, after).unwrap();
        loader.write_buffer(new, 0, bytes).unwrap();
        let loaded = loader.finish().unwrap();
        self.d.adopt(loaded).unwrap().buffers[0]
    }
    fn read(&mut self, r: Readback) -> Vec<u8> {
        self.d.read(r).unwrap().unwrap()
    }
}
