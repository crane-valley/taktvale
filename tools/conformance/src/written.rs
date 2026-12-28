use super::*;

const WRITTEN: Access = Access::STORAGE_WRITE;

pub fn cases<D: Device>() -> Vec<Case<D>> {
    vec![
        ("textures that compute writes", forms),
        ("one mip read while the next is written", mips),
        ("a texture that one binding reads and writes", again),
        ("transients that begin with a dispatch", transients),
        ("drawn, written and drawn again", between),
    ]
}

pub(crate) struct Program {
    pub layout: GroupLayout,
    pub pipeline: ComputePipeline,
}
impl Program {
    pub fn new<D: Device>(b: &mut Bed<D>, entry: &str, slots: &[Slot]) -> Self {
        let layout = b.layout(slots);
        let signature = b.signature([Some(layout), None, None], DrawData::None);
        let code = b.code(entry, Stages::COMPUTE);
        let desc = ComputePipelineDesc {
            name: entry,
            signature,
            shader: Shader {
                name: entry,
                code: &code,
                needs: ShaderFeatures::NONE,
            },
            group_size: [8, 8, 1],
        };
        let pipeline = b.d.create_compute_pipelines(&[desc]).unwrap()[0];
        Self { layout, pipeline }
    }
    pub fn run<C: Commands>(&self, c: C, group: Group, size: [u32; 2], slices: u32) -> C {
        let mut p = c.compute("write", None);
        p.pipeline(self.pipeline);
        p.group(0, group);
        p.dispatch([size[0].div_ceil(8), size[1].div_ceil(8), slices]);
        p.end()
    }
}

pub(crate) fn slot(dimension: Dimension, format: Format, read: bool) -> Slot {
    let binding = Binding::TextureWrite {
        dimension,
        format,
        read,
    };
    Slot::new(1, Stages::COMPUTE, binding)
}
pub(crate) fn one(texture: Texture, mip: u32) -> TextureView {
    TextureView {
        mips: (mip, 1),
        ..TextureView::plain(texture)
    }
}
fn mip(texture: Texture, mip: u32, before: Access, after: Access) -> Barrier {
    Barrier::Texture {
        texture,
        mips: (mip, 1),
        layers: (0, 1),
        before,
        after,
    }
}
pub(crate) fn color(x: u32, y: u32) -> [u8; 4] {
    [x as u8, y as u8, (x ^ y) as u8, 255]
}
pub(crate) fn check(bytes: &[u8], width: u32, what: &str, want: impl Fn(u32, u32) -> [u8; 4]) {
    for (i, got) in (0..).zip(bytes.as_chunks().0) {
        let (x, y) = (i % width, i / width);
        assert_eq!(*got, want(x, y), "{what} at {x}, {y}")
    }
}

struct Form {
    entry: &'static str,
    desc: TextureDesc<'static>,
    view: (Dimension, u32, (u32, u32)),
    want: fn([u32; 3]) -> [f32; 4],
}

fn forms<D: Device>(b: &mut Bed<D>) {
    let uses = TextureUse::STORAGE_WRITE | TextureUse::COPY_SOURCE | TextureUse::COPY_TARGET;
    let flat = |format, side| TextureDesc::flat("form", format, [side; 2], uses);
    let bytes = |[x, y, _]: [u32; 3]| color(x, y).map(f32::from);
    let brick = |[x, y, z]: [u32; 3]| [x as f32, y as f32, z as f32, 255.];
    let forms = [
        Form {
            entry: "colors_compute",
            desc: TextureDesc {
                mips: 3,
                ..flat(COLOR, 64)
            },
            view: (Dimension::D2, 1, (0, 1)),
            want: bytes,
        },
        Form {
            entry: "halves_compute",
            desc: TextureDesc {
                layers: 4,
                ..flat(Format::Rgba16Float, 32)
            },
            view: (Dimension::D2Array, 0, (1, 2)),
            want: |[x, y, z]| [x as f32, y as f32, z as f32 + 0.5, -1.],
        },
        Form {
            entry: "words_compute",
            desc: TextureDesc {
                layers: 3,
                ..flat(Format::R32Uint, 64)
            },
            view: (Dimension::D2, 0, (0, 1)),
            want: |[x, y, _]| [(x + y * 1000 + 7) as f32, 0., 0., 0.],
        },
        Form {
            entry: "bricks_compute",
            desc: TextureDesc {
                shape: Shape::Volume { depth: 6 },
                mips: 2,
                ..flat(COLOR, 16)
            },
            view: (Dimension::D3, 1, (0, 1)),
            want: brick,
        },
        Form {
            entry: "layers_compute",
            desc: TextureDesc {
                shape: Shape::Cube,
                layers: 6,
                ..flat(COLOR, 16)
            },
            view: (Dimension::D2Array, 0, (1, 4)),
            want: brick,
        },
    ];
    for form in &forms {
        let (desc, (dimension, mip, layers)) = (&form.desc, form.view);
        let program = Program::new(b, form.entry, &[slot(dimension, desc.format, false)]);
        let texture = b.d.create_texture(desc).unwrap();
        let view = TextureView {
            texture,
            dimension,
            mips: (mip, 1),
            layers,
        };
        let group = b.group(program.layout, &[(1, Resource::TextureWrite(view))]);
        let volume = matches!(desc.shape, Shape::Volume { .. });
        let slices = if volume { desc.slices(mip) } else { layers.1 };
        let first = if volume { 0 } else { layers.0 };
        let holds = |m: u32, l: u32| m == mip && (first..first + slices).contains(&l);
        let whole = |before, after| Barrier::Texture {
            texture,
            mips: (0, desc.mips),
            layers: (0, desc.layers),
            before,
            after,
        };
        let written = |before, after| Barrier::Texture {
            texture,
            mips: view.mips,
            layers,
            before,
            after,
        };
        let parts: Vec<(u32, u32)> = (0..desc.mips)
            .flat_map(|m| (0..desc.slices(m)).map(move |l| (m, l)))
            .collect();
        let at = |(mip, layer)| TexturePart {
            mip,
            layer,
            ..TexturePart::whole(texture)
        };
        let mut read = vec![];
        play!(b, |c| {
            c.barriers(&[whole(Access::NONE, Access::COPY_TARGET)]);
            let mut p = c.copies("before", None);
            for &part in &parts {
                let size = desc.mip_size(part.0);
                let bytes = vec![0x40; desc.format.bytes(size) as usize];
                p.write_texture(at(part), size, desc.format.row_bytes(size[0]), &bytes)
            }
            c = p.end();
            c.barriers(&[written(Access::COPY_TARGET, WRITTEN)]);
            c = program.run(c, group, desc.mip_size(mip), slices);
            c.barriers(&[written(WRITTEN, Access::COPY_TARGET)]);
            c.barriers(&[whole(Access::COPY_TARGET, GREATEST)]);
            let mut p = c.copies("read", None);
            for &part in &parts {
                read.push(p.read_texture(at(part), desc.mip_size(part.0)).unwrap())
            }
            p.end()
        });
        for (&(m, l), r) in parts.iter().zip(read) {
            let bytes = b.read(r);
            if !holds(m, l) {
                let same = bytes.iter().all(|&b| b == 0x40);
                assert!(same, "{} touched mip {m}, layer {l}", form.entry);
                continue;
            }
            let (width, texel) = (desc.mip_size(m)[0], desc.format.block_bytes() as usize);
            for (i, t) in (0..).zip(bytes.chunks(texel)) {
                let got = match desc.format {
                    Format::Rgba16Float => [0, 2, 4, 6].map(|i| half([t[i], t[i + 1]])),
                    Format::R32Uint => {
                        let word = u32::from_le_bytes(t.try_into().unwrap());
                        [word as f32, 0., 0., 0.]
                    }
                    _ => [0, 1, 2, 3].map(|i| t[i] as f32),
                };
                let place = [i % width, i / width, l - first];
                assert_eq!(got, (form.want)(place), "{} at {place:?}", form.entry)
            }
        }
    }
}

fn mips<D: Device>(b: &mut Bed<D>) {
    let uses = TextureUse::STORAGE_WRITE | TextureUse::SAMPLED | TextureUse::COPY_SOURCE;
    let desc = TextureDesc {
        mips: 3,
        ..TextureDesc::flat("chain", COLOR, SIZE, uses)
    };
    let chain = b.d.create_texture(&desc).unwrap();
    let write = slot(Dimension::D2, COLOR, false);
    let sampled = |stages| {
        let binding = Binding::Sampled {
            dimension: Dimension::D2,
            sample: Sample::Float,
        };
        Slot::new(0, stages, binding)
    };
    let fill = Program::new(b, "colors_compute", &[write]);
    let coarser = Program::new(b, "coarser_compute", &[sampled(Stages::COMPUTE), write]);
    let first = b.group(fill.layout, &[(1, Resource::TextureWrite(one(chain, 0)))]);
    let steps = [1, 2].map(|m| {
        let from = Resource::Texture(one(chain, m - 1));
        let to = Resource::TextureWrite(one(chain, m));
        (m, b.group(coarser.layout, &[(0, from), (1, to)]))
    });
    let layout = b.layout(&[sampled(Stages::FRAGMENT)]);
    let signature = b.signature([Some(layout), None, None], DrawData::None);
    let look = Look::new(
        "half_vertex",
        "depth_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    let see = b.pipeline(&look);
    let seen = b.group(layout, &[(0, Resource::Texture(one(chain, 1)))]);
    let picture = b.picture();
    let target = b.target(picture, None);
    let (drawn, mut read) = (Access::SAMPLED_FRAGMENT, vec![]);
    play!(b, |c| {
        c.barriers(&[mip(chain, 0, Access::NONE, WRITTEN)]);
        c = fill.run(c, first, SIZE, 1);
        for (m, group) in steps {
            c.barriers(&[
                mip(chain, m - 1, WRITTEN, Access::SAMPLED_COMPUTE),
                mip(chain, m, Access::NONE, WRITTEN),
            ]);
            c = coarser.run(c, group, desc.mip_size(m), 1)
        }
        c.barriers(&[
            mip(chain, 1, Access::SAMPLED_COMPUTE, drawn),
            change(picture, Access::NONE, Access::COLOR),
        ]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(see);
        p.group(0, seen);
        p.scissor(Rect::of([32; 2]));
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[
            mip(chain, 0, Access::SAMPLED_COMPUTE, GREATEST),
            mip(chain, 1, drawn, GREATEST),
            mip(chain, 2, WRITTEN, GREATEST),
            change(picture, Access::COLOR, GREATEST),
        ]);
        let mut p = c.copies("read", None);
        for m in 0..3 {
            let part = TexturePart {
                mip: m,
                ..TexturePart::whole(chain)
            };
            read.push(p.read_texture(part, desc.mip_size(m)).unwrap())
        }
        read.push(p.read_texture(TexturePart::whole(picture), SIZE).unwrap());
        p.end()
    });
    let turned = |[r, g, b, a]: [u8; 4]| [g, b, r, a];
    let want = |m: u32, x: u32, y: u32| {
        let start = color(x << m, y << m);
        (0..m).fold(start, |c, _| turned(c))
    };
    for m in 0..3 {
        let bytes = b.read(read[m as usize]);
        let name = format!("mip {m}");
        check(&bytes, 64 >> m, &name, |x, y| want(m, x, y))
    }
    let bytes = b.read(read[3]);
    check(&bytes, 64, "the picture", |x, y| {
        if x < 32 && y < 32 {
            [want(1, x, y)[0], 0, 0, 255]
        } else {
            [0; 4]
        }
    })
}

fn again<D: Device>(b: &mut Bed<D>) {
    let format = Format::R32Uint;
    let uses = TextureUse::STORAGE_WRITE | TextureUse::COPY_SOURCE;
    let texture = b.texture(format, uses);
    let fill = Program::new(b, "words_compute", &[slot(Dimension::D2, format, false)]);
    let sum = Program::new(b, "sum_compute", &[slot(Dimension::D2, format, true)]);
    let bound = [(1, Resource::TextureWrite(TextureView::plain(texture)))];
    let groups = [&fill, &sum].map(|p| b.group(p.layout, &bound));
    let read;
    play!(b, |c| {
        c.barriers(&[change(texture, Access::NONE, WRITTEN)]);
        c = fill.run(c, groups[0], SIZE, 1);
        for _ in 0..2 {
            c.barriers(&[change(texture, WRITTEN, WRITTEN)]);
            c = sum.run(c, groups[1], SIZE, 1)
        }
        c.barriers(&[change(texture, WRITTEN, GREATEST)]);
        let mut p = c.copies("read", None);
        read = p.read_texture(TexturePart::whole(texture), SIZE).unwrap();
        p.end()
    });
    let bytes = b.read(read);
    check(&bytes, 64, "the sum", |x, y| {
        (((x + y * 1000 + 7) * 3 + x) * 3 + x).to_le_bytes()
    })
}

fn transients<D: Device>(b: &mut Bed<D>) {
    let written = TextureUse::STORAGE_WRITE | TextureUse::COPY_SOURCE;
    let one = |at, uses| TransientDesc {
        texture: TextureDesc::flat("transient", COLOR, SIZE, uses),
        span: (at, at),
        on_tile: false,
    };
    let drawn = written | TextureUse::COLOR;
    let descs = [one(0, drawn), one(1, written), one(2, drawn)];
    let made = b.d.create_transients(&descs).unwrap();
    assert!(made[0].shares.contains(&2) && made[2].shares.contains(&0));
    let program = Program::new(b, "colors_compute", &[slot(Dimension::D2, COLOR, false)]);
    let groups = [0, 1, 2].map(|i| {
        let view = TextureView::plain(made[i].texture);
        b.group(program.layout, &[(1, Resource::TextureWrite(view))])
    });
    let targets = [0, 2].map(|i| b.target(made[i].texture, None));
    let steps = [(0, 0), (1, 9), (2, 9), (0, 9), (1, 9), (2, 1), (0, 9)].repeat(2);
    let ops = [cleared([0.2, 0.4, 0.6, 1.])];
    let mut read = vec![];
    play!(b, |c| {
        let mut last = [Access::NONE; 3];
        for &(i, target) in &steps {
            let texture = made[i].texture;
            let after = if target == 9 { WRITTEN } else { Access::COLOR };
            let others = made[i].shares.iter().map(|&o| last[o]);
            c.barriers(&[Barrier::Begin {
                texture,
                before: last[i],
                others: others.fold(Access::NONE, |a, b| a | b),
                after,
            }]);
            c = if target == 9 {
                program.run(c, groups[i], SIZE, 1)
            } else {
                c.raster(&pass(targets[target], &ops)).end()
            };
            c.barriers(&[change(texture, after, GREATEST)]);
            last[i] = GREATEST;
            let mut p = c.copies("read", None);
            read.push(p.read_texture(TexturePart::whole(texture), SIZE).unwrap());
            c = p.end()
        }
        c
    });
    for (n, (r, (_, target))) in read.into_iter().zip(steps).enumerate() {
        let bytes = b.read(r);
        check(&bytes, 64, &format!("step {n}"), |x, y| {
            if target == 9 {
                color(x, y)
            } else {
                [51, 102, 153, 255]
            }
        })
    }
}

fn between<D: Device>(b: &mut Bed<D>) {
    let picture = b.texture(
        COLOR,
        TextureUse::COLOR | TextureUse::STORAGE_WRITE | TextureUse::COPY_SOURCE,
    );
    let target = b.target(picture, None);
    let program = Program::new(b, "colors_compute", &[slot(Dimension::D2, COLOR, false)]);
    let view = TextureView::plain(picture);
    let group = b.group(program.layout, &[(1, Resource::TextureWrite(view))]);
    let look = Look::new(
        "half_vertex",
        "white_fragment",
        b.bare(),
        outputs(&[COLOR], None),
    );
    let white = b.pipeline(&look);
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        c = c.raster(&pass(target, &[cleared([0., 0., 1., 1.])])).end();
        c.barriers(&[change(picture, Access::COLOR, WRITTEN)]);
        c = program.run(c, group, [32, 64], 1);
        c.barriers(&[change(picture, WRITTEN, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &KEEP));
        p.pipeline(white);
        p.scissor(columns(1, 2));
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut p = c.copies("read", None);
        read = p.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        p.end()
    });
    let bytes = b.read(read);
    check(&bytes, 64, "the picture", |x, y| match x {
        0..16 => color(x, y),
        16..32 => [255; 4],
        _ => [0, 0, 255, 255],
    })
}
