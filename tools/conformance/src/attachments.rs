use super::*;

pub fn cases<D: Device>() -> Vec<Case<D>> {
    vec![
        ("depth tested and sampled", depth),
        ("depth compared by a sampler", compared),
        ("depth bias", bias),
        ("pixel inputs", inputs),
        ("a pass after a pass that only read", again),
        ("depth sampled around a pass that only reads it", around),
        ("integer targets cleared", integers),
        ("one layer of depth thrown away", thrown_away),
        ("samples resolved", resolve),
        ("samples resolved and drawn on", drawn_on),
        ("a part of a target", area),
        ("mips and layers as targets", parts),
        ("transients share memory", transients),
        ("memory handed on between transients", handed_on),
    ]
}

fn state(compare: Compare, write: bool) -> Option<DepthState> {
    Some(DepthState {
        compare,
        write,
        bias: (0, 0.),
    })
}
fn depth_ops(load: Load<f32>, read_only: bool) -> Option<DepthOps> {
    Some(DepthOps {
        load,
        store: Store::Keep,
        read_only,
    })
}
fn seen(slot: u8, binding: Binding) -> Slot {
    Slot::new(slot, Stages::FRAGMENT, binding)
}
const DEPTH_MAP: Binding = Binding::Sampled {
    dimension: Dimension::D2,
    sample: Sample::Depth,
};

fn depth<D: Device>(b: &mut Bed<D>) {
    let format = b.depth_format();
    let map = b.texture(format, TextureUse::DEPTH | TextureUse::SAMPLED);
    let (picture, bare) = (b.picture(), b.bare());
    let target = b.target(picture, Some(map));
    let flat = b.target(picture, None);
    let layout = b.layout(&[seen(0, DEPTH_MAP)]);
    let group = b.group(layout, &[(0, Resource::Texture(TextureView::plain(map)))]);
    let reading = b.signature([Some(layout), None, None], DrawData::None);
    let both = outputs(&[COLOR], Some(format));
    let ramp = b.pipeline(&Look {
        depth: state(Compare::GreaterEqual, true),
        ..Look::new("ramp_vertex", "white_fragment", bare, both.clone())
    });
    let at_once = b.d.support().caps.sampled_depth_attachment;
    let shown = b.pipeline(&Look {
        depth: at_once.then(|| state(Compare::Greater, false).unwrap()),
        ..Look::new(
            "half_vertex",
            "depth_fragment",
            reading,
            if at_once {
                both
            } else {
                outputs(&[COLOR], None)
            },
        )
    });
    let after = if at_once {
        Access::DEPTH_READ | Access::SAMPLED_FRAGMENT
    } else {
        Access::SAMPLED_FRAGMENT
    };
    let read;
    play!(b, |c| {
        c.barriers(&[
            change(picture, Access::NONE, Access::COLOR),
            change(map, Access::NONE, Access::DEPTH_WRITE),
        ]);
        let mut p = c.raster(&PassDesc {
            depth: depth_ops(Load::Clear(0.), false),
            ..pass(target, &BLACK)
        });
        p.pipeline(ramp);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[
            change(picture, Access::COLOR, Access::COLOR),
            change(map, Access::DEPTH_WRITE, after),
        ]);
        let mut p = c.raster(&PassDesc {
            depth: depth_ops(Load::Keep, true).filter(|_| at_once),
            ..pass(if at_once { target } else { flat }, &KEEP)
        });
        p.pipeline(shown);
        p.group(0, group);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let at = |x| pixel(&picture, x, 20);
    assert!(near(at(16), [66, 0, 0, 255]), "{:?}", at(16));
    let right = if at_once { [255; 4] } else { [193, 0, 0, 255] };
    assert!(near(at(48), right), "{:?}", at(48))
}

fn compared<D: Device>(b: &mut Bed<D>) {
    let format = b.depth_format();
    let map = b.texture(format, TextureUse::DEPTH | TextureUse::SAMPLED);
    let (picture, bare) = (b.picture(), b.bare());
    let fill =
        b.d.create_target(&TargetDesc {
            name: "map",
            colors: &[],
            resolves: &[],
            depth: Some(DepthView {
                texture: map,
                layer: 0,
            }),
            inputs: &[],
        })
        .unwrap();
    let target = b.target(picture, None);
    let closer = SamplerDesc {
        filter: Filter::Linear,
        mips: Filter::Nearest,
        address: Address::Clamp,
        anisotropy: 1,
        compare: Some(Compare::GreaterEqual),
    };
    let layout = b.layout(&[seen(0, DEPTH_MAP), seen(1, Binding::Sampler(closer))]);
    let group = b.group(layout, &[(0, Resource::Texture(TextureView::plain(map)))]);
    let reading = b.signature([Some(layout), None, None], DrawData::None);
    let code = b.code("ramp_vertex", Stages::VERTEX);
    let only = outputs(&[], Some(format));
    let ramp =
        b.d.create_pipelines(&[PipelineDesc {
            name: "ramp",
            signature: bare,
            vertex: Shader {
                name: "ramp_vertex",
                code: &code,
                needs: ShaderFeatures::NONE,
            },
            fragment: None,
            streams: &[],
            topology: Topology::Triangles,
            cull: Cull::None,
            outputs: &only,
            blends: &[],
            depth: state(Compare::Always, true),
        }])
        .unwrap()[0];
    let one = outputs(&[COLOR], None);
    let shown = b.pipeline(&Look::new("half_vertex", "compare_fragment", reading, one));
    let read;
    play!(b, |c| {
        c.barriers(&[
            change(picture, Access::NONE, Access::COLOR),
            change(map, Access::NONE, Access::DEPTH_WRITE),
        ]);
        let mut p = c.raster(&PassDesc {
            depth: depth_ops(Load::Undefined, false),
            ..pass(fill, &[])
        });
        p.pipeline(ramp);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[change(map, Access::DEPTH_WRITE, Access::SAMPLED_FRAGMENT)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(shown);
        p.group(0, group);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let at = |x| pixel(&picture, x, 20)[0];
    assert_eq!([at(8), at(56)], [255, 0])
}

fn bias<D: Device>(b: &mut Bed<D>) {
    let format = b.depth_format();
    let map = b.texture(format, TextureUse::DEPTH);
    let (picture, signature) = (b.picture(), b.bare());
    let target = b.target(picture, Some(map));
    let mut look = |compare, bias| {
        b.pipeline(&Look {
            depth: Some(DepthState {
                compare,
                write: compare == Compare::Always,
                bias,
            }),
            ..Look::new(
                "ramp_vertex",
                "white_fragment",
                signature,
                outputs(&[COLOR], Some(format)),
            )
        })
    };
    let first = look(Compare::Always, (0, 0.));
    let looks = [(64, 0.), (-64, 0.), (0, 2.), (0, -2.)].map(|b| look(Compare::Greater, b));
    let read;
    play!(b, |c| {
        c.barriers(&[
            change(picture, Access::NONE, Access::COLOR),
            change(map, Access::NONE, Access::DEPTH_WRITE),
        ]);
        let p = PassDesc {
            depth: depth_ops(Load::Clear(0.), false),
            ..pass(target, &BLACK)
        };
        let mut p = c.raster(&p);
        p.pipeline(first);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[
            change(picture, Access::COLOR, Access::COLOR),
            change(map, Access::DEPTH_WRITE, Access::DEPTH_READ),
        ]);
        let p = PassDesc {
            depth: depth_ops(Load::Keep, true),
            ..pass(target, &BLACK)
        };
        let mut p = c.raster(&p);
        for (i, look) in (0..).zip(looks) {
            p.pipeline(look);
            p.scissor(columns(i, i + 1));
            p.draw(0..3, 0..1)
        }
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let got = [0, 1, 2, 3].map(|i| pixel(&picture, i * 16 + 8, 8)[0]);
    assert_eq!(got, [255, 0, 255, 0])
}

struct Inputs {
    first: Target,
    second: [Target; 2],
    group: Group,
    write: Pipeline,
    read: [Pipeline; 2],
    textures: [Texture; 4],
}
fn inputs_of<D: Device>(b: &mut Bed<D>) -> Inputs {
    let format = b.depth_format();
    let input = TextureUse::PIXEL_INPUT;
    let color = b.texture(COLOR, TextureUse::COLOR | input);
    let depth = b.texture(format, TextureUse::DEPTH | input);
    let pictures = [0; 2].map(|_| b.picture());
    let bare = b.bare();
    let first = b.target(color, Some(depth));
    let slot = |input, sample| seen(input + 1, Binding::PixelInput { input, sample });
    let layout = b.layout(&[slot(0, Sample::Float), slot(1, Sample::Depth)]);
    let plain = |t| Resource::Texture(TextureView::plain(t));
    let group = b.group(layout, &[(1, plain(color)), (2, plain(depth))]);
    let signature = b.signature([Some(layout), None, None], DrawData::None);
    let write = b.pipeline(&Look {
        depth: state(Compare::Always, true),
        ..Look::new(
            "ramp_vertex",
            "faces_fragment",
            bare,
            outputs(&[COLOR], Some(format)),
        )
    });
    let mut made = vec![];
    for (picture, tested) in pictures.into_iter().zip([false, true]) {
        let target =
            b.d.create_target(&TargetDesc {
                name: "inputs",
                colors: &[view(picture)],
                resolves: &[],
                depth: tested.then_some(DepthView {
                    texture: depth,
                    layer: 0,
                }),
                inputs: &[Some(color), Some(depth)],
            })
            .unwrap();
        let outputs = Outputs {
            inputs: vec![Some(COLOR), Some(format)],
            ..outputs(&[COLOR], tested.then_some(format))
        };
        let read = b.pipeline(&Look {
            depth: state(Compare::Greater, false).filter(|_| tested),
            ..Look::new("half_vertex", "inputs_fragment", signature, outputs)
        });
        made.push((target, read))
    }
    Inputs {
        first,
        second: [made[0].0, made[1].0],
        group,
        write,
        read: [made[0].1, made[1].1],
        textures: [color, depth, pictures[0], pictures[1]],
    }
}

fn inputs<D: Device>(b: &mut Bed<D>) {
    let i = inputs_of(b);
    let [color, depth, plain, tested] = i.textures;
    let read;
    let input = Access::PIXEL_INPUT;
    play!(b, |c| {
        c.barriers(&[
            change(color, Access::NONE, Access::COLOR),
            change(depth, Access::NONE, Access::DEPTH_WRITE),
            change(plain, Access::NONE, Access::COLOR),
            change(tested, Access::NONE, Access::COLOR),
        ]);
        let mut p = c.raster(&PassDesc {
            depth: depth_ops(Load::Clear(0.), false),
            ..pass(i.first, &BLACK)
        });
        p.pipeline(i.write);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[
            change(color, Access::COLOR, input),
            change(depth, Access::DEPTH_WRITE, input | Access::DEPTH_READ),
        ]);
        for (at, target) in i.second.into_iter().enumerate() {
            let mut p = c.raster(&PassDesc {
                depth: depth_ops(Load::Keep, true).filter(|_| at == 1),
                ..pass(target, &BLACK)
            });
            p.pipeline(i.read[at]);
            p.group(0, i.group);
            p.draw(0..3, 0..1);
            c = p.end()
        }
        c.barriers(&[plain, tested].map(|t| change(t, Access::COLOR, GREATEST)));
        let mut c = c.copies("read", None);
        read = [plain, tested].map(|t| c.read_texture(TexturePart::whole(t), SIZE).unwrap());
        c.end()
    });
    let [plain, tested] = read.map(|r| b.read(r));
    let of = |p: &[u8]| [16, 48].map(|x| pixel(p, x, 40));
    let [left, right] = of(&plain);
    assert!(near(left, [255, 66, 0, 255]), "{left:?}");
    assert!(near(right, [255, 193, 0, 255]), "{right:?}");
    let [left, right] = of(&tested);
    assert!(near(left, [255, 66, 0, 255]), "{left:?}");
    assert_eq!(right, [0; 4])
}

fn again<D: Device>(b: &mut Bed<D>) {
    let i = inputs_of(b);
    let [color, depth, _, tested] = i.textures;
    let reads = Access::PIXEL_INPUT | Access::DEPTH_READ;
    let read;
    play!(b, |c| {
        c.barriers(&[
            change(color, Access::NONE, Access::COLOR),
            change(depth, Access::NONE, Access::DEPTH_WRITE),
            change(tested, Access::NONE, Access::COLOR),
        ]);
        let mut p = c.raster(&PassDesc {
            depth: depth_ops(Load::Clear(0.), false),
            ..pass(i.first, &BLACK)
        });
        p.pipeline(i.write);
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[
            change(color, Access::COLOR, Access::PIXEL_INPUT),
            change(depth, Access::DEPTH_WRITE, reads),
        ]);
        for round in 0..3 {
            if round > 0 {
                c.barriers(&[change(tested, Access::COLOR, Access::COLOR)])
            }
            let mut p = c.raster(&PassDesc {
                depth: depth_ops(Load::Keep, true),
                ..pass(i.second[1], &BLACK)
            });
            p.pipeline(i.read[1]);
            p.group(0, i.group);
            p.draw(0..3, 0..1);
            c = p.end()
        }
        c.barriers(&[
            change(tested, Access::COLOR, GREATEST),
            change(depth, reads, Access::DEPTH_WRITE),
            change(color, Access::PIXEL_INPUT, Access::COLOR),
        ]);
        let mut p = c.raster(&PassDesc {
            depth: depth_ops(Load::Clear(0.), false),
            ..pass(i.first, &BLACK)
        });
        p.pipeline(i.write);
        p.draw(0..3, 0..1);
        let mut c = p.end().copies("read", None);
        read = c.read_texture(TexturePart::whole(tested), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let left = pixel(&picture, 16, 40);
    assert!(near(left, [255, 66, 0, 255]), "{left:?}")
}

fn around<D: Device>(b: &mut Bed<D>) {
    let format = b.depth_format();
    let map = b.texture(format, TextureUse::DEPTH | TextureUse::SAMPLED);
    let (picture, bare) = (b.picture(), b.bare());
    let (tested, flat) = (b.target(picture, Some(map)), b.target(picture, None));
    let layout = b.layout(&[seen(0, DEPTH_MAP)]);
    let group = b.group(layout, &[(0, Resource::Texture(TextureView::plain(map)))]);
    let reading = b.signature([Some(layout), None, None], DrawData::None);
    let mut drawn = |vertex, compare, write| {
        b.pipeline(&Look {
            depth: state(compare, write),
            ..Look::new(
                vertex,
                "white_fragment",
                bare,
                outputs(&[COLOR], Some(format)),
            )
        })
    };
    let ramp = drawn("ramp_vertex", Compare::Always, true);
    let half = drawn("half_vertex", Compare::Greater, false);
    let sample = b.pipeline(&Look::new(
        "half_vertex",
        "depth_fragment",
        reading,
        outputs(&[COLOR], None),
    ));
    let read;
    play!(b, |c| {
        c.barriers(&[
            change(picture, Access::NONE, Access::COLOR),
            change(map, Access::NONE, Access::DEPTH_WRITE),
        ]);
        let mut p = c.raster(&PassDesc {
            depth: depth_ops(Load::Clear(0.), false),
            ..pass(tested, &BLACK)
        });
        p.pipeline(ramp);
        p.draw(0..3, 0..1);
        c = p.end();
        let reads = Access::DEPTH_READ | Access::SAMPLED_FRAGMENT;
        c.barriers(&[change(map, Access::DEPTH_WRITE, reads)]);
        for samples in [true, false, true] {
            c.barriers(&[change(picture, Access::COLOR, Access::COLOR)]);
            let mut p = c.raster(&PassDesc {
                depth: depth_ops(Load::Keep, true).filter(|_| !samples),
                ..pass(if samples { flat } else { tested }, &BLACK)
            });
            p.pipeline(if samples { sample } else { half });
            if samples {
                p.group(0, group)
            }
            p.draw(0..3, 0..1);
            c = p.end()
        }
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let seen = [16, 48].map(|x| pixel(&picture, x, 20)[0]);
    assert!(
        seen[0].abs_diff(66) <= 2 && seen[1].abs_diff(193) <= 2,
        "{seen:?}"
    )
}

fn integers<D: Device>(b: &mut Bed<D>) {
    for (format, value) in [(Format::R32Uint, 70_000.), (Format::R32Sint, -70_000.)] {
        let texture = b.texture(format, TextureUse::COLOR | TextureUse::COPY_SOURCE);
        let target = b.target(texture, None);
        let read;
        play!(b, |c| {
            c.barriers(&[change(texture, Access::NONE, Access::COLOR)]);
            c = c.raster(&pass(target, &[cleared([value; 4])])).end();
            c.barriers(&[change(texture, Access::COLOR, GREATEST)]);
            let mut c = c.copies("read", None);
            read = c.read_texture(TexturePart::whole(texture), SIZE).unwrap();
            c.end()
        });
        let bytes = b.read(read);
        assert_eq!(i32::from_le_bytes(pixel(&bytes, 9, 9)), value as i32)
    }
}

fn thrown_away<D: Device>(b: &mut Bed<D>) {
    for format in [Format::D16Unorm, Format::D24Unorm, Format::D32Float] {
        if !b.d.support().formats.allows(format, FormatUse::DEPTH) {
            continue;
        }
        let uses = TextureUse::DEPTH;
        let map =
            b.d.create_texture(&TextureDesc {
                layers: 2,
                ..TextureDesc::flat("layers", format, SIZE, uses)
            })
            .unwrap();
        let (picture, bare) = (b.picture(), b.bare());
        let [kept, lost] = [0, 1].map(|layer| {
            b.d.create_target(&TargetDesc {
                name: "layer",
                colors: &[view(picture)],
                resolves: &[],
                depth: Some(DepthView {
                    texture: map,
                    layer,
                }),
                inputs: &[],
            })
            .unwrap()
        });
        let mut drawn = |vertex, compare, write| {
            b.pipeline(&Look {
                depth: state(compare, write),
                ..Look::new(
                    vertex,
                    "white_fragment",
                    bare,
                    outputs(&[COLOR], Some(format)),
                )
            })
        };
        let ramp = drawn("ramp_vertex", Compare::Always, true);
        let flat = drawn("half_vertex", Compare::Always, true);
        let half = drawn("half_vertex", Compare::Greater, false);
        let thrown = DepthOps {
            load: Load::Undefined,
            store: Store::Discard,
            read_only: false,
        };
        let steps = [
            (kept, ramp, depth_ops(Load::Clear(0.), false)),
            (lost, flat, Some(thrown)),
            (kept, half, depth_ops(Load::Keep, true)),
        ];
        let read;
        play!(b, |c| {
            c.barriers(&[
                change(picture, Access::NONE, Access::COLOR),
                Barrier::Texture {
                    texture: map,
                    mips: (0, 1),
                    layers: (0, 2),
                    before: Access::NONE,
                    after: Access::DEPTH_WRITE,
                },
            ]);
            for (i, (target, pipeline, depth)) in steps.into_iter().enumerate() {
                if i > 0 {
                    c.barriers(&[change(picture, Access::COLOR, Access::COLOR)])
                }
                if i == 2 {
                    c.barriers(&[change(map, Access::DEPTH_WRITE, Access::DEPTH_READ)])
                }
                let mut p = c.raster(&PassDesc {
                    depth,
                    ..pass(target, &BLACK)
                });
                p.pipeline(pipeline);
                p.draw(0..3, 0..1);
                c = p.end()
            }
            c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
            let mut c = c.copies("read", None);
            read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
            c.end()
        });
        let picture = b.read(read);
        let seen = [16, 48].map(|x| pixel(&picture, x, 20)[0]);
        assert_eq!(seen, [255, 0], "{format:?}")
    }
}

fn resolve<D: Device>(b: &mut Bed<D>) {
    let samples =
        b.d.create_texture(&TextureDesc {
            samples: 4,
            ..TextureDesc::flat("samples", COLOR, SIZE, TextureUse::COLOR)
        })
        .unwrap();
    let (picture, signature) = (b.picture(), b.bare());
    let target =
        b.d.create_target(&TargetDesc {
            name: "samples",
            colors: &[view(samples)],
            resolves: &[Some(view(picture))],
            depth: None,
            inputs: &[],
        })
        .unwrap();
    let outputs = Outputs {
        samples: 4,
        ..outputs(&[COLOR], None)
    };
    let look = Look::new("faces_vertex", "faces_fragment", signature, outputs);
    let pipeline = b.pipeline(&look);
    let ops = [ColorOps {
        store: Store::Discard,
        ..BLACK[0]
    }];
    let read;
    play!(b, |c| {
        c.barriers(&[
            change(samples, Access::NONE, Access::COLOR),
            change(picture, Access::NONE, Access::RESOLVE),
        ]);
        let mut p = c.raster(&pass(target, &ops));
        p.pipeline(pipeline);
        p.draw(0..6, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::RESOLVE, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    assert_eq!(pixel(&picture, 4, 60), [255, 0, 0, 255]);
    let partly = picture.as_chunks::<4>().0.iter();
    let partly = partly.filter(|p| !matches!(p[3], 0 | 255)).count();
    assert!(
        (32..256).contains(&partly),
        "{partly} pixels are partly covered"
    )
}

fn drawn_on<D: Device>(b: &mut Bed<D>) {
    let samples =
        b.d.create_texture(&TextureDesc {
            samples: 4,
            ..TextureDesc::flat("samples", COLOR, SIZE, TextureUse::COLOR)
        })
        .unwrap();
    let pictures = [0; 2].map(|_| b.picture());
    let targets = pictures.map(|picture| {
        b.d.create_target(&TargetDesc {
            name: "samples",
            colors: &[view(samples)],
            resolves: &[Some(view(picture))],
            depth: None,
            inputs: &[],
        })
        .unwrap()
    });
    let signature = b.bare();
    let outputs = Outputs {
        samples: 4,
        ..outputs(&[COLOR], None)
    };
    let look = Look::new("half_vertex", "white_fragment", signature, outputs);
    let white = b.pipeline(&look);
    let read;
    play!(b, |c| {
        c.barriers(&[change(samples, Access::NONE, Access::COLOR)]);
        c.barriers(&pictures.map(|p| change(p, Access::NONE, Access::RESOLVE)));
        for (i, target) in (0..).zip(targets) {
            if i > 0 {
                c.barriers(&[change(samples, Access::COLOR, Access::COLOR)])
            }
            let mut p = c.raster(&pass(target, if i == 0 { &BLACK } else { &KEEP }));
            p.pipeline(white);
            p.scissor(columns(i, i + 1));
            p.draw(0..3, 0..1);
            c = p.end()
        }
        c.barriers(&pictures.map(|p| change(p, Access::RESOLVE, GREATEST)));
        let mut c = c.copies("read", None);
        read = pictures.map(|p| c.read_texture(TexturePart::whole(p), SIZE).unwrap());
        c.end()
    });
    let seen = read.map(|r| {
        let picture = b.read(r);
        [8, 24].map(|x| pixel(&picture, x, 8)[0])
    });
    assert_eq!(seen, [[255, 0], [255; 2]])
}

fn area<D: Device>(b: &mut Bed<D>) {
    let (picture, signature) = (b.picture(), b.bare());
    let target = b.target(picture, None);
    let look = Look::new(
        "half_vertex",
        "white_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    let pipeline = b.pipeline(&look);
    let read;
    play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        c = c.raster(&pass(target, &BLACK)).end();
        c.barriers(&[change(picture, Access::COLOR, Access::COLOR)]);
        let part = Rect {
            x: 8,
            y: 40,
            w: 16,
            h: 8,
        };
        let mut p = c.raster(&PassDesc {
            area: Some(part),
            ..pass(target, &KEEP)
        });
        p.pipeline(pipeline);
        p.scissor(Rect {
            x: 0,
            w: 20,
            ..Rect::of(SIZE)
        });
        p.draw(0..3, 0..1);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
        c.end()
    });
    let picture = b.read(read);
    let white = |x, y| pixel(&picture, x, y) == [255; 4];
    let filled = (0..64 * 64).filter(|i| white(i % 64, i / 64)).count();
    assert!(
        filled == 12 * 8 && white(8, 40) && white(19, 47),
        "{filled}"
    )
}

fn parts<D: Device>(b: &mut Bed<D>) {
    let desc = TextureDesc {
        layers: 2,
        mips: 3,
        ..TextureDesc::flat(
            "parts",
            COLOR,
            [16; 2],
            TextureUse::COLOR | TextureUse::COPY_SOURCE,
        )
    };
    let texture = b.d.create_texture(&desc).unwrap();
    let ops = [cleared([1., 0., 0., 1.])];
    let all: Vec<(u32, u32)> = (0..2).flat_map(|l| (0..3).map(move |m| (m, l))).collect();
    let mut targets = vec![];
    for &(mip, layer) in &all {
        let colors = [ColorView::Texture {
            texture,
            mip,
            layer,
        }];
        let desc = TargetDesc {
            name: "part",
            colors: &colors,
            resolves: &[],
            depth: None,
            inputs: &[],
        };
        targets.push(b.d.create_target(&desc).unwrap())
    }
    let whole = |before, after| Barrier::Texture {
        texture,
        mips: (0, 3),
        layers: (0, 2),
        before,
        after,
    };
    let mut read = vec![];
    play!(b, |c| {
        c.barriers(&[whole(Access::NONE, Access::COLOR)]);
        c = c.raster(&pass(targets[0], &ops)).end();
        for (i, target) in targets.iter().enumerate().skip(1) {
            let ops = [cleared([0., i as f32 * 20. / 255., 0., 1.])];
            c = c.raster(&pass(*target, &ops)).end()
        }
        c.barriers(&[whole(Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        for &(mip, layer) in &all {
            let part = TexturePart {
                mip,
                layer,
                ..TexturePart::whole(texture)
            };
            read.push(c.read_texture(part, desc.mip_size(mip)).unwrap())
        }
        c.end()
    });
    for (i, r) in read.into_iter().enumerate() {
        let bytes = b.read(r);
        let want = if i == 0 {
            [255, 0, 0, 255]
        } else {
            [0, i as u8 * 20, 0, 255]
        };
        assert_eq!(bytes.len() as u64, COLOR.bytes(desc.mip_size(all[i].0)));
        assert!(bytes.as_chunks().0.iter().all(|p| *p == want), "part {i}")
    }
}

fn transients<D: Device>(b: &mut Bed<D>) {
    let kept = TextureUse::COLOR | TextureUse::COPY_SOURCE;
    let one = |span| TransientDesc {
        texture: TextureDesc::flat("transient", COLOR, SIZE, kept),
        span,
        on_tile: false,
    };
    let tile = TransientDesc {
        texture: TextureDesc::flat("tile", b.depth_format(), SIZE, TextureUse::DEPTH),
        span: (0, 1),
        on_tile: true,
    };
    let made =
        b.d.create_transients(&[one((0, 0)), one((1, 1)), tile])
            .unwrap();
    assert!(!made[2].shares.contains(&0) && !made[2].shares.contains(&1));
    let textures = [made[0].texture, made[1].texture];
    let targets = textures.map(|t| b.target(t, Some(made[2].texture)));
    let mut read = vec![];
    play!(b, |c| {
        let mut last = [Access::NONE; 2];
        let mut depth = Access::NONE;
        for round in 0..4 {
            let at = round % 2;
            c.barriers(&[
                Barrier::Begin {
                    texture: textures[at],
                    before: last[at],
                    others: if made[at].shares.is_empty() {
                        Access::NONE
                    } else {
                        last[1 - at]
                    },
                    after: Access::COLOR,
                },
                Barrier::Begin {
                    texture: made[2].texture,
                    before: depth,
                    others: Access::NONE,
                    after: Access::DEPTH_WRITE,
                },
            ]);
            depth = Access::DEPTH_WRITE;
            let ops = [cleared([round as f32 / 5., 0., 1., 1.])];
            c = c
                .raster(&PassDesc {
                    depth: Some(DepthOps {
                        load: Load::Clear(0.),
                        store: Store::Discard,
                        read_only: false,
                    }),
                    ..pass(targets[at], &ops)
                })
                .end();
            c.barriers(&[change(textures[at], Access::COLOR, GREATEST)]);
            last[at] = GREATEST;
            let mut p = c.copies("read", None);
            read.push(
                p.read_texture(TexturePart::whole(textures[at]), SIZE)
                    .unwrap(),
            );
            c = p.end()
        }
        c
    });
    for (round, r) in read.into_iter().enumerate() {
        let bytes = b.read(r);
        let want = [round as u8 * 51, 0, 255, 255];
        assert!(
            bytes.as_chunks().0.iter().all(|p| *p == want),
            "round {round}"
        )
    }
}

// The first transient is filled slowly, so that its writes land in the picture of the second
// one if nothing holds them back.
fn handed_on<D: Device>(b: &mut Bed<D>) {
    const ROUNDS: usize = 24;
    let size = [256; 2];
    let one = |span| TransientDesc {
        texture: TextureDesc::flat(
            "transient",
            COLOR,
            size,
            TextureUse::COLOR | TextureUse::COPY_SOURCE,
        ),
        span,
        on_tile: false,
    };
    let made =
        b.d.create_transients(&[one((0, 0)), one((1, 1)), one((0, 1))])
            .unwrap();
    assert_eq!([&made[0].shares[..], &made[1].shares], [&[1], &[0]]);
    assert!(made[2].shares.is_empty());
    let [first, second, kept] = [0, 1, 2].map(|i| made[i].texture);
    let targets = [first, second, kept].map(|t| b.target(t, None));
    let add = BlendOp::Add {
        src: Factor::One,
        dst: Factor::One,
    };
    let look = Look {
        blend: Some(Blend {
            color: add,
            alpha: add,
        }),
        ..Look::new(
            "half_vertex",
            "white_fragment",
            b.bare(),
            outputs(&[COLOR], None),
        )
    };
    let layers = b.pipeline(&look);
    let flat = b.pipeline(&Look {
        blend: None,
        ..look
    });
    let right = Rect {
        x: 128,
        w: 128,
        ..Rect::of(size)
    };
    let tone = |round: usize| [round as f32 / 51., 1., 0., 1.];
    let mut read = vec![];
    let last;
    play!(b, |c| {
        c.barriers(&[change(kept, Access::NONE, Access::COLOR)]);
        c = c
            .raster(&pass(targets[2], &[cleared([0.2, 0.4, 0.6, 1.])]))
            .end();
        c.barriers(&[change(kept, Access::COLOR, GREATEST)]);
        let mut before = [Access::NONE; 2];
        for round in 0..ROUNDS {
            c.barriers(&[Barrier::Begin {
                texture: first,
                before: before[0],
                others: before[1],
                after: Access::COLOR,
            }]);
            let mut p = c.raster(&pass(targets[0], &BLACK));
            p.pipeline(layers);
            p.draw(0..3, 0..200);
            c = p.end();
            before[0] = Access::COLOR;
            c.barriers(&[Barrier::Begin {
                texture: second,
                before: before[1],
                others: before[0],
                after: Access::COLOR,
            }]);
            let mut p = c.raster(&pass(targets[1], &[cleared(tone(round))]));
            p.pipeline(flat);
            p.scissor(right);
            p.draw(0..3, 0..1);
            c = p.end();
            c.barriers(&[change(second, Access::COLOR, GREATEST)]);
            before[1] = GREATEST;
            let mut p = c.copies("read", None);
            read.push(p.read_texture(TexturePart::whole(second), size).unwrap());
            c = p.end()
        }
        let mut p = c.copies("read", None);
        last = p.read_texture(TexturePart::whole(kept), size).unwrap();
        p.end()
    });
    let wrong = |bytes: &[u8], want: &dyn Fn(usize) -> [u8; 4]| {
        let pixels = bytes.as_chunks().0.iter().enumerate();
        pixels.filter(|(i, p)| **p != want(i % 256)).count()
    };
    for (round, r) in read.into_iter().enumerate() {
        let left = [round as u8 * 5, 255, 0, 255];
        let bytes = b.read(r);
        let bad = wrong(&bytes, &|x| if x < 128 { left } else { [255; 4] });
        assert_eq!(bad, 0, "pixels of round {round}")
    }
    let bytes = b.read(last);
    assert_eq!(wrong(&bytes, &|_| [51, 102, 153, 255]), 0, "pixels kept")
}
