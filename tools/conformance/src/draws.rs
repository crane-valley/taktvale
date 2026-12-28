use super::*;

pub fn cases<D: Device>() -> Vec<Case<D>> {
    vec![
        ("streams and instance numbers", streams),
        ("as many streams as the limit says", last_stream),
        ("indexed draws", indexed),
        ("faces and y", faces),
        ("position in a pixel", position),
        ("per-draw data", data),
        ("blending", blending),
        ("a turned picture", turned),
        ("compute and indirect dispatch", compute),
        ("storage in the vertex stage", stored),
        ("cubes, layers and volumes", views),
    ]
}

const COLUMN: [VertexStream; 1] = [VertexStream {
    stride: 4,
    rate: Rate::Instance,
    attributes: &[Attribute {
        location: 0,
        offset: 0,
        format: VertexFormat::U32,
    }],
}];

/// The upper left eighth of the picture, 32 by 16 pixels, goes round the
/// corners clockwise.
fn turned<D: Device>(b: &mut Bed<D>) {
    let stages = Stages::GRAPHICS;
    let signature = b.signature([None; GROUPS], DrawData::Inline { bytes: 32, stages });
    let look = Look::new(
        "turned_vertex",
        "tint_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    let pipeline = b.pipeline(&look);
    let places = [
        [[0, 0], [32, 16]],
        [[48, 0], [64, 32]],
        [[32, 48], [64, 64]],
        [[0, 32], [16, 64]],
    ];
    for (turn, [from, to]) in Turn::ALL.into_iter().zip(places) {
        let [cos, sin] = taktvale_kit::turn::of(turn);
        let area = [-1., 0.5, 0., 1.];
        let data = floats(&[area, [cos, sin, 0., 0.]].concat());
        let picture = b.picture();
        let target = b.target(picture, None);
        let read;
        play!(b, |c| {
            c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
            let mut p = c.raster(&pass(target, &BLACK));
            p.pipeline(pipeline);
            p.data(&data);
            p.draw(0..6, 0..1);
            c = p.end();
            c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
            let mut copies = c.copies("read", None);
            read = copies
                .read_texture(TexturePart::whole(picture), SIZE)
                .unwrap();
            copies.end()
        });
        let bytes = b.read(read);
        for y in 0..64 {
            for x in 0..64 {
                let inside = (from[0]..to[0]).contains(&x) && (from[1]..to[1]).contains(&y);
                let seen = pixel(&bytes, x, y);
                assert_eq!(seen == [255; 4], inside, "{turn:?} at {x}, {y}: {seen:?}")
            }
        }
    }
}

fn streams<D: Device>(b: &mut Bed<D>) {
    let signature = b.bare();
    let look = Look {
        streams: &COLUMN,
        ..Look::new(
            "column_vertex",
            "tint_fragment",
            signature,
            outputs(&[COLOR], None),
        )
    };
    let pipeline = b.pipeline(&look);
    let ids = b.buffer(BufferUse::VERTEX, Access::VERTEX, &bytes_of(&[3, 0, 2, 1]));
    let free = u32::from(b.d.support().caps.indirect_first_instance);
    let first = |instances, first_instance| DrawArgs {
        vertices: 6,
        instances,
        first_vertex: 0,
        first_instance,
    };
    let args = [first(2, free), first(1, 2 * free)].map(|a| a.words());
    let args = b.buffer(
        BufferUse::INDIRECT,
        Access::INDIRECT,
        &bytes_of(args.as_flattened()),
    );
    let picture = b.picture();
    let target = b.target(picture, None);
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(pipeline);
        p.vertices(0, ids, 0);
        let top = Rect {
            h: 32,
            ..Rect::of(SIZE)
        };
        p.scissor(top);
        p.draw(0..6, 1..3);
        p.scissor(Rect { y: 32, ..top });
        p.draw_indirect(args, 0, 2);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let at = |x, y| pixel(&picture, x, y);
    let of = |instance: u8, column: u8| [(instance + 1) * 40, column * 40, 0, 255];
    assert_eq!([at(8, 8), at(24, 8)], [of(0, 0), [0; 4]]);
    assert_eq!([at(40, 8), at(56, 8)], [of(1, 2), [0; 4]]);
    if free == 1 {
        // Instances 1 and 2 of the stream, then 2 again as the first of a draw.
        assert_eq!([at(8, 40), at(40, 40)], [of(0, 0), of(0, 2)]);
        assert_eq!([at(24, 40), at(56, 40)], [[0; 4]; 2])
    } else {
        assert_eq!([at(8, 40), at(56, 40)], [of(1, 0), of(0, 3)]);
        assert_eq!([at(24, 40), at(40, 40)], [[0; 4]; 2])
    }
}

fn last_stream<D: Device>(b: &mut Bed<D>) {
    let signature = b.bare();
    let unread = VertexStream {
        attributes: &[],
        ..COLUMN[0]
    };
    let mut streams = vec![unread; b.d.support().limits.vertex_buffers as usize];
    let last = streams.len() - 1;
    streams[last] = COLUMN[0];
    let look = Look {
        streams: &streams,
        ..Look::new(
            "column_vertex",
            "tint_fragment",
            signature,
            outputs(&[COLOR], None),
        )
    };
    let pipeline = b.pipeline(&look);
    let ids = b.buffer(BufferUse::VERTEX, Access::VERTEX, &bytes_of(&[0, 2]));
    let picture = b.picture();
    let target = b.target(picture, None);
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(pipeline);
        for i in 0..streams.len() {
            p.vertices(i, ids, if i == last { 4 } else { 0 })
        }
        p.draw(0..6, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let seen = [0, 1, 2, 3].map(|i| pixel(&picture, 8 + 16 * i, 8));
    assert_eq!(seen, [[0; 4], [0; 4], [40, 80, 0, 255], [0; 4]])
}

fn indexed<D: Device>(b: &mut Bed<D>) {
    let signature = b.bare();
    let streams = [
        VertexStream {
            stride: 8,
            rate: Rate::Vertex,
            attributes: &[Attribute {
                location: 0,
                offset: 0,
                format: VertexFormat::F32x2,
            }],
        },
        VertexStream {
            stride: 8,
            rate: Rate::Vertex,
            attributes: &[Attribute {
                location: 1,
                offset: 4,
                format: VertexFormat::Unorm8x4,
            }],
        },
    ];
    let look = Look {
        streams: &streams,
        ..Look::new(
            "corner_vertex",
            "tint_fragment",
            signature,
            outputs(&[COLOR], None),
        )
    };
    let pipeline = b.pipeline(&look);
    let quad = |x: f32| [x, -1., x + 0.5, -1., x + 0.5, 1., x, 1.];
    let corners = [quad(-1.), quad(-0.5), quad(0.), quad(0.5)];
    let corners = b.buffer(
        BufferUse::VERTEX,
        Access::VERTEX,
        &floats(corners.as_flattened()),
    );
    let mut tints = vec![0xdead_beef; 1];
    for of in [0xffu32, 0xff00, 0xff_0000, 0xff_ffff] {
        tints.extend([0, of, 0, of, 0, of, 0, of])
    }
    let tints = b.buffer(BufferUse::VERTEX, Access::VERTEX, &bytes_of(&tints));
    let small: Vec<u8> = [9u16, 9, 0, 1, 2, 0, 2, 3]
        .iter()
        .flat_map(|i| i.to_le_bytes())
        .collect();
    let small = b.buffer(BufferUse::INDEX, Access::INDEX, &small);
    let large = b.buffer(
        BufferUse::INDEX,
        Access::INDEX,
        &bytes_of(&[4, 5, 6, 4, 6, 7]),
    );
    let args = DrawIndexedArgs {
        indices: 6,
        instances: 1,
        first_index: 2,
        base_vertex: 12,
        first_instance: 0,
    };
    let args = b.buffer(
        BufferUse::INDIRECT,
        Access::INDIRECT,
        &bytes_of(&args.words()),
    );
    let picture = b.picture();
    let target = b.target(picture, None);
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(pipeline);
        p.vertices(0, corners, 0);
        p.vertices(1, tints, 4);
        p.indices(small, 0, IndexFormat::U16);
        p.draw_indexed(2..8, 0, 0..1);
        p.draw_indexed_indirect(args, 0, 1);
        p.indices(small, 4, IndexFormat::U16);
        p.draw_indexed(0..6, 8, 0..2);
        p.indices(large, 0, IndexFormat::U32);
        p.draw_indexed(0..6, 0, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let at = |x| pixel(&picture, x, 32);
    assert_eq!([at(8), at(24)], [[255, 0, 0, 100], [0, 255, 0, 100]]);
    assert_eq!([at(40), at(56)], [[0, 0, 255, 200], [255, 255, 255, 100]])
}

fn faces<D: Device>(b: &mut Bed<D>) {
    let signature = b.bare();
    let look = Look::new(
        "faces_vertex",
        "faces_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    let (front, back, none) = ([255, 0, 0, 255], [0, 255, 0, 255], [0; 4]);
    for (cull, left, right) in [
        (Cull::None, front, back),
        (Cull::Back, front, none),
        (Cull::Front, none, back),
    ] {
        let pipeline = b.pipeline(&Look {
            cull,
            ..look.clone()
        });
        let picture = b.picture();
        let target = b.target(picture, None);
        let read;
        play!(b, |c| {
            c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
            let mut p = c.raster(&pass(target, &BLACK));
            p.pipeline(pipeline);
            p.draw(0..6, 0..1);
            c = p.end();
            c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
            let mut c = c.copies("read", None);
            read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
            c.end()
        });
        let picture = b.read(read);
        let low = [pixel(&picture, 24, 60), pixel(&picture, 40, 60)];
        let high = [pixel(&picture, 24, 4), pixel(&picture, 60, 4)];
        assert_eq!((low, high), ([left, right], [none; 2]), "{cull:?}")
    }
}

fn position<D: Device>(b: &mut Bed<D>) {
    let format = Format::Rgba16Float;
    let signature = b.bare();
    let outputs = outputs(&[format], None);
    let pipeline = b.pipeline(&Look::new(
        "deep_vertex",
        "position_fragment",
        signature,
        outputs,
    ));
    let picture = b.texture(format, TextureUse::COLOR | TextureUse::COPY_SOURCE);
    let target = b.target(picture, None);
    let read;
    let size = [2, 1];
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(pipeline);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        let part = TexturePart {
            origin: [3, 5],
            ..TexturePart::whole(picture)
        };
        read = c.read_texture(part, size).unwrap();
        c.end()
    });
    let bytes = b.read(read);
    let values: Vec<f32> = bytes.as_chunks().0.iter().map(|b| half(*b)).collect();
    assert_eq!(values, [3.5, 5.5, 0.5, 2., 4.5, 5.5, 0.5, 2.])
}

fn data<D: Device>(b: &mut Bed<D>) {
    let stages = Stages::GRAPHICS;
    let small = b.signature([None; GROUPS], DrawData::Inline { bytes: 32, stages });
    let large = b.signature([None; GROUPS], DrawData::Range { bytes: 176, stages });
    let outputs = outputs(&[COLOR], None);
    let small = b.pipeline(&Look::new(
        "small_vertex",
        "small_fragment",
        small,
        outputs.clone(),
    ));
    let large = b.pipeline(&Look::new("large_vertex", "large_fragment", large, outputs));
    let picture = b.picture();
    let target = b.target(picture, None);
    let row = |i: usize| {
        let x = -1. + i as f32 / 4.;
        ([x, -1., x + 0.25, 1.], [i as f32 * 30. / 255., 1., 0., 1.])
    };
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        for i in 0..8 {
            let (area, tint) = row(i);
            if i % 2 == 0 {
                p.pipeline(small);
                p.data(&floats(&[area, tint].concat()))
            } else {
                p.pipeline(large);
                p.data(&floats(&[&area[..], &[0.; 36], &tint].concat()))
            }
            p.draw(0..6, 0..1)
        }
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    for i in 0..8 {
        assert_eq!(pixel(&picture, i * 8 + 4, 9), [i as u8 * 30, 255, 0, 255])
    }
}

fn blending<D: Device>(b: &mut Bed<D>) {
    let stages = Stages::GRAPHICS;
    let signature = b.signature([None; GROUPS], DrawData::Inline { bytes: 32, stages });
    let add = |src, dst| BlendOp::Add { src, dst };
    let picture = b.picture();
    let target = b.target(picture, None);
    let whole = [-1., -1., 1., 1.];
    let colors = [cleared([0.2, 0.4, 0.6, 0.5])];
    let modes = [
        add(Factor::One, Factor::One),
        add(Factor::SrcAlpha, Factor::OneMinusSrcAlpha),
        BlendOp::Min,
        BlendOp::Max,
    ];
    let looks = modes.map(|color| {
        b.pipeline(&Look {
            blend: Some(Blend {
                color,
                alpha: add(Factor::Zero, Factor::One),
            }),
            ..Look::new(
                "small_vertex",
                "small_fragment",
                signature,
                outputs(&[COLOR], None),
            )
        })
    });
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &colors));
        for (i, look) in (0..).zip(looks) {
            p.pipeline(look);
            p.data(&floats(&[whole, [0.4, 0.4, 0.2, 0.25]].concat()));
            p.scissor(columns(i, i + 1));
            p.draw(0..6, 0..1)
        }
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let want = [
        [153, 204, 204, 128],
        [64, 102, 128, 128],
        [51, 102, 51, 128],
        [102, 102, 153, 128],
    ];
    for (i, want) in want.into_iter().enumerate() {
        let got = pixel(&picture, i * 16 + 8, 30);
        assert!(near(got, want), "mode {i} gave {got:?}, not {want:?}")
    }
}

fn compute<D: Device>(b: &mut Bed<D>) {
    let step = Stages::COMPUTE;
    let layout = b.layout(&[
        Slot::new(0, step, Binding::Constant { size: 16 }),
        Slot::new(0, step, Binding::Storage { stride: 4 }),
        Slot::new(0, step, Binding::StorageWrite { stride: 4 }),
    ]);
    let data = DrawData::Inline {
        bytes: 16,
        stages: step,
    };
    let signature = b.signature([None, Some(layout), None], data);
    let code = b.code("fill_compute", step);
    let name = "fill_compute";
    let pipeline =
        b.d.create_compute_pipelines(&[ComputePipelineDesc {
            name,
            signature,
            shader: Shader {
                name,
                code: &code,
                needs: ShaderFeatures::NONE,
            },
            group_size: [8, 1, 1],
        }])
        .unwrap()[0];
    let limits = b.d.support().limits.clone();
    let (at, align) = (
        limits.constant_align as usize,
        limits.storage_align as usize,
    );
    let mut constants = vec![0; at + 16];
    constants[at..at + 4].copy_from_slice(&1000u32.to_le_bytes());
    let constants = b.buffer(BufferUse::CONSTANT, Access::CONSTANT, &constants);
    let mut given = vec![0xff; align.next_multiple_of(4) + 16];
    let from = given.len() - 16;
    given[from..].copy_from_slice(&bytes_of(&[0, 100, 200, 300]));
    let given = b.buffer(BufferUse::STORAGE, Access::STORAGE_COMPUTE, &given);
    let groups = b.buffer(
        BufferUse::INDIRECT,
        Access::INDIRECT,
        &bytes_of(&[7, 2, 1, 1]),
    );
    let uses = BufferUse::STORAGE_WRITE | BufferUse::COPY_SOURCE;
    let filled = [0; 2].map(|_| b.blank_buffer(64, uses));
    let range = |buffer, offset, size| BufferRange {
        buffer,
        offset,
        size,
    };
    let group = filled.map(|filled| {
        b.group(
            layout,
            &[
                (0, Resource::Constant(range(constants, at as u64, 16))),
                (0, Resource::Storage(range(given, from as u64, 16))),
                (0, Resource::StorageWrite(range(filled, 0, 64))),
            ],
        )
    });
    let written = Access::STORAGE_WRITE;
    let read;
    play!(b, |c| {
        c.barriers(&filled.map(|f| change_buffer(f, Access::NONE, written)));
        let mut p = c.compute("fill", None);
        p.pipeline(pipeline);
        p.group(1, group[0]);
        p.data(&bytes_of(&[7, 1, 0, 0]));
        p.dispatch([2, 1, 1]);
        p.group(1, group[1]);
        p.data(&bytes_of(&[9, 10, 0, 0]));
        p.dispatch_indirect(groups, 4);
        c = p.end();
        c.barriers(&filled.map(|f| change_buffer(f, written, GREATEST)));
        let mut c = c.copies("read", None);
        read = filled.map(|f| c.read_buffer(f, 0, 64).unwrap());
        c.end()
    });
    let got = read.map(|r| b.read(r));
    let of = |start, step| (0..16u32).map(move |i| start + i * step + 1000 + i % 4 * 100);
    let all = |start, step| bytes_of(&of(start, step).collect::<Vec<u32>>());
    assert_eq!(got, [all(7, 1), all(9, 10)])
}

fn stored<D: Device>(b: &mut Bed<D>) {
    let layout = b.layout(&[Slot::new(
        0,
        Stages::VERTEX,
        Binding::Storage { stride: 16 },
    )]);
    let signature = b.signature([None, None, Some(layout)], DrawData::None);
    let look = Look::new(
        "stored_vertex",
        "tint_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    let pipeline = b.pipeline(&look);
    let tints: Vec<f32> = (0..4).flat_map(|i| [i as f32 / 5., 1., 0., 1.]).collect();
    let tints = b.buffer(BufferUse::STORAGE, Access::STORAGE_VERTEX, &floats(&tints));
    let range = BufferRange {
        buffer: tints,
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
        p.pipeline(pipeline);
        p.group(2, group);
        p.draw(0..6, 0..4);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    for i in 0..4 {
        assert_eq!(pixel(&picture, i * 16 + 8, 8), [i as u8 * 51, 255, 0, 255])
    }
}

fn views<D: Device>(b: &mut Bed<D>) {
    let seen = Access::SAMPLED_FRAGMENT;
    let uses = TextureUse::SAMPLED | TextureUse::COPY_TARGET;
    let cube = TextureDesc {
        shape: Shape::Cube,
        layers: 6,
        ..TextureDesc::flat("cube", COLOR, [2; 2], uses)
    };
    let layers = TextureDesc {
        layers: 2,
        mips: 2,
        ..TextureDesc::flat("layers", COLOR, [4; 2], uses)
    };
    let volume = TextureDesc {
        shape: Shape::Volume { depth: 2 },
        ..TextureDesc::flat("volume", COLOR, [2; 2], uses)
    };
    let mut loader = b.d.loader().unwrap();
    let mut load = |desc: &TextureDesc, value: fn(u32, u32) -> u8| {
        let texture = loader.create_texture(desc, seen).unwrap();
        for mip in 0..desc.mips {
            for layer in 0..desc.slices(mip) {
                let size = desc.mip_size(mip);
                let mut bytes = vec![255; (size[0] * size[1] * 4) as usize];
                bytes[..4].fill(value(mip, layer));
                let part = NewPart {
                    texture,
                    mip,
                    layer,
                    origin: [0; 2],
                };
                loader
                    .write_texture(part, size, size[0] * 4, &bytes)
                    .unwrap()
            }
        }
    };
    load(&cube, |_, layer| layer as u8 * 40 + 20);
    load(&layers, |mip, layer| (mip * 100 + layer * 10) as u8);
    load(&volume, |_, layer| layer as u8 * 60);
    let loaded = loader.finish().unwrap();
    let textures = b.d.adopt(loaded).unwrap().textures;
    let descs = [cube, layers, volume];
    let read = |dimension| Binding::Sampled {
        dimension,
        sample: Sample::Filtered,
    };
    let nearest = SamplerDesc {
        filter: Filter::Nearest,
        mips: Filter::Nearest,
        address: Address::Clamp,
        anisotropy: 1,
        compare: None,
    };
    let see = Stages::FRAGMENT;
    let layout = b.layout(&[
        Slot::new(0, see, read(Dimension::Cube)),
        Slot::new(1, see, read(Dimension::D2Array)),
        Slot::new(2, see, read(Dimension::D3)),
        Slot::new(0, see, Binding::Sampler(nearest)),
    ]);
    let bound: Vec<_> = (0..)
        .zip(textures.iter().zip(&descs))
        .map(|(i, (t, desc))| (i, Resource::Texture(TextureView::full(*t, desc))))
        .collect();
    let group = b.group(layout, &bound);
    let signature = b.signature([Some(layout), None, None], DrawData::None);
    let look = Look::new(
        "half_vertex",
        "views_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    let pipeline = b.pipeline(&look);
    let picture = b.picture();
    let target = b.target(picture, None);
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(pipeline);
        p.group(0, group);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let got: Vec<u8> = (0..8).map(|i| pixel(&picture, i * 8 + 4, 20)[0]).collect();
    assert_eq!(got, [20, 60, 100, 140, 180, 220, 110, 60])
}
