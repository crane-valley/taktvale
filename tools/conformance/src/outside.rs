use super::{
    written::{Program, check, color, one, slot},
    *,
};

pub struct Things {
    pub words: Buffer,
    pub picture: Texture,
    pub outputs: Outputs,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Draws {
    /// Only another heap, viewport and scissor.
    Nothing,
    /// The whole pass in green, cut to the left quarter.
    Mesh,
}

pub trait Foreign<D: Device>: Sized {
    fn new(d: &D, things: &Things) -> Result<Self>;
    fn meshes(&self) -> bool;
    /// Runs `fill` of `outside.hlsl`. What was `handed` over is in
    /// `Access::EXTERNAL`, else in `Access::STORAGE_WRITE`.
    fn fill<'a: 'r, 'r>(&self, c: &mut CommandsOf<'a, 'r, D>, handed: bool)
    where
        D: 'a,
        D::Recording<'a>: 'r;
    fn draw<'a: 'r, 'r>(&self, r: &mut <CommandsOf<'a, 'r, D> as Commands>::Raster, draws: Draws)
    where
        D: 'a,
        D::Recording<'a>: 'r;
}

pub fn run_outside<D: Device, F: Foreign<D>>(bench: &Bench<D>) -> Vec<String> {
    let name = |n: &str, handed| format!("{n}, handed over: {handed}");
    let mut out = vec![];
    for handed in [false, true] {
        let name = name("native calls between two passes", handed);
        out.extend(play_one(bench, &name, |b| fill::<D, F>(b, handed)))
    }
    for draws in [Draws::Nothing, Draws::Mesh] {
        let name = format!("native calls inside of a pass, {draws:?}");
        out.extend(play_one(bench, &name, |b| draw::<D, F>(b, draws)))
    }
    let name = "a draw after native calls needs a pipeline";
    out.extend(play_one(bench, name, forgets::<D, F>));
    out
}

fn things<D: Device>(b: &mut Bed<D>) -> Things {
    let words: Vec<u32> = (0..SIZE[0] * SIZE[1]).collect();
    let uses = BufferUse::STORAGE_WRITE | BufferUse::COPY_SOURCE;
    Things {
        words: b.buffer(uses, Access::STORAGE_WRITE, &bytes_of(&words)),
        picture: b.texture(COLOR, TextureUse::STORAGE_WRITE | TextureUse::COPY_SOURCE),
        outputs: outputs(&[COLOR], None),
    }
}

fn fill<D: Device, F: Foreign<D>>(b: &mut Bed<D>, handed: bool) {
    let written = Access::STORAGE_WRITE;
    let all = things(b);
    let foreign = F::new(&b.d, &all).unwrap();
    let uses = TextureUse::STORAGE_WRITE | TextureUse::COPY_SOURCE;
    let program = Program::new(b, "colors_compute", &[slot(Dimension::D2, COLOR, false)]);
    let around = [0; 2].map(|_| b.texture(COLOR, uses));
    let groups = around.map(|t| b.group(program.layout, &[(1, Resource::TextureWrite(one(t, 0)))]));
    let now = if handed { Access::EXTERNAL } else { written };
    let (pictures, words);
    play!(b, |c| {
        c.barriers(&around.map(|t| change(t, Access::NONE, written)));
        c = program.run(c, groups[0], SIZE, 1);
        if handed {
            c.barriers(&[change_buffer(all.words, written, now)])
        }
        c.barriers(&[change(all.picture, Access::NONE, now)]);
        foreign.fill(&mut c, handed);
        c = program.run(c, groups[1], SIZE, 1);
        c.barriers(&around.map(|t| change(t, written, GREATEST)));
        c.barriers(&[
            change(all.picture, now, GREATEST),
            change_buffer(all.words, now, GREATEST),
        ]);
        let mut p = c.copies("read", None);
        pictures = [around[0], around[1], all.picture]
            .map(|t| p.read_texture(TexturePart::whole(t), SIZE).unwrap());
        words = p.read_buffer(all.words, 0, 4096 * 4).unwrap();
        p.end()
    });
    let [first, second, own] = pictures.map(|p| b.read(p));
    check(&first, 64, "the pass before", color);
    check(&second, 64, "the pass after", color);
    let word = |x: u32, y: u32| (y * 64 + x) * 2 + 1;
    check(&own, 64, "the native calls", |x, y| {
        [x as u8, y as u8, word(x, y) as u8, 255]
    });
    let want: Vec<u32> = (0..4096).map(|i| i * 2 + 1).collect();
    assert_eq!(b.read(words), bytes_of(&want))
}

fn draw<D: Device, F: Foreign<D>>(b: &mut Bed<D>, draws: Draws) {
    let all = things(b);
    let foreign = F::new(&b.d, &all).unwrap();
    if draws == Draws::Mesh && !foreign.meshes() {
        b.cannot = Some("mesh shaders".into());
        return;
    }
    let look = Look::new(
        "half_vertex",
        "white_fragment",
        b.bare(),
        all.outputs.clone(),
    );
    let white = b.pipeline(&look);
    let binding = Binding::Storage { stride: 16 };
    let layout = b.layout(&[Slot::new(0, Stages::VERTEX, binding)]);
    let signature = b.signature([None, None, Some(layout)], DrawData::None);
    let look = Look::new("stored_vertex", "tint_fragment", signature, all.outputs);
    let stored = b.pipeline(&look);
    let buffer = b.buffer(
        BufferUse::STORAGE,
        Access::STORAGE_VERTEX,
        &floats(&[1.; 16]),
    );
    let range = BufferRange {
        buffer,
        offset: 0,
        size: 64,
    };
    let group = b.group(layout, &[(0, Resource::Storage(range))]);
    let picture = b.picture();
    let target = b.target(picture, None);
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(white);
        p.scissor(columns(3, 4));
        p.draw(0..3, 0..1);
        p.scissor(columns(1, 2));
        foreign.draw(&mut p, draws);
        p.pipeline(stored);
        p.group(2, group);
        p.draw(0..6, 0..4);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut p = c.copies("read", None);
        read = p.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        p.end()
    });
    let green = if draws == Draws::Mesh {
        [0, 255, 0, 255]
    } else {
        [0; 4]
    };
    let bytes = b.read(read);
    check(&bytes, 64, "the picture", |x, _| match x / 16 {
        0 => green,
        1 | 3 => [255; 4],
        _ => [0; 4],
    })
}

fn forgets<D: Device, F: Foreign<D>>(b: &mut Bed<D>) {
    let all = things(b);
    let foreign = F::new(&b.d, &all).unwrap();
    let look = Look::new("half_vertex", "white_fragment", b.bare(), all.outputs);
    let white = b.pipeline(&look);
    let picture = b.picture();
    let target = b.target(picture, None);
    let recording = b.d.record().unwrap();
    let mut c = recording.commands().unwrap();
    c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
    let mut p = c.raster(&pass(target, &BLACK));
    p.pipeline(white);
    p.draw(0..3, 0..1);
    foreign.draw(&mut p, Draws::Nothing);
    p.draw(0..3, 0..1);
    let done = p.end().finish();
    let why = recording.submit([done]).unwrap_err().to_string();
    assert!(why.contains("no pipeline is set"), "{why}")
}
