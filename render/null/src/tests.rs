use crate::{Config, NullDevice, Work};
use std::{sync::Barrier as Meet, thread};
use taktvale_gpu::*;

const FULL: Stages = Stages::GRAPHICS;
const PIXEL: Stages = Stages::FRAGMENT;
const SHADER: Shader = Shader {
    name: "test",
    code: &[],
    needs: ShaderFeatures::NONE,
};

fn device() -> NullDevice {
    NullDevice::new(Config::default()).unwrap()
}
fn texture(format: Format, side: u32, uses: TextureUse) -> TextureDesc<'static> {
    TextureDesc::flat("texture", format, [side; 2], uses)
}
fn play(
    d: &mut NullDevice,
    record: impl FnOnce(crate::NullCommands<'_>) -> crate::NullCommands<'_>,
) -> Result<Submission> {
    let recording = d.record()?;
    let finished = record(recording.commands()?).finish();
    recording.submit([finished])
}
fn color() -> TextureDesc<'static> {
    texture(
        Format::Rgba16Float,
        64,
        TextureUse::COLOR | TextureUse::SAMPLED | TextureUse::PIXEL_INPUT,
    )
}
fn target(d: &mut NullDevice, texture: Texture) -> Target {
    let colors = [ColorView::Texture {
        texture,
        mip: 0,
        layer: 0,
    }];
    d.create_target(&TargetDesc {
        name: "target",
        colors: &colors,
        ..Default::default()
    })
    .unwrap()
}
fn pass<T>(
    target: Target,
    load: Load<[f32; 4]>,
    store: Store,
    run: impl FnOnce(PassDesc) -> T,
) -> T {
    run(PassDesc {
        name: "pass",
        target,
        colors: &[ColorOps { load, store }],
        depth: None,
        area: None,
        timer: None,
    })
}
fn to(texture: Texture, before: Access, after: Access) -> Barrier {
    Barrier::Texture {
        texture,
        mips: (0, 1),
        layers: (0, 1),
        before,
        after,
    }
}
fn message<T: std::fmt::Debug>(result: Result<T>) -> String {
    result.unwrap_err().to_string()
}

struct Reader {
    out: Texture,
    target: Target,
    group: Group,
    pipeline: Pipeline,
}
fn reader(d: &mut NullDevice, source: Texture) -> Reader {
    let sampled = Binding::Sampled {
        dimension: Dimension::D2,
        sample: Sample::Filtered,
    };
    let slots = [
        Slot::new(0, PIXEL, sampled),
        Slot::new(0, PIXEL, Binding::Sampler(SamplerDesc::LINEAR)),
    ];
    let layout = d
        .create_group_layout(&GroupLayoutDesc {
            name: "layout",
            slots: &slots,
        })
        .unwrap();
    let bound = [Bound {
        register: 0,
        resource: Resource::Texture(TextureView::plain(source)),
    }];
    let group = d
        .create_group(&GroupDesc {
            name: "group",
            layout,
            bound: &bound,
        })
        .unwrap();
    let data = DrawData::Inline {
        bytes: 16,
        stages: PIXEL,
    };
    let signature = d
        .create_signature(&SignatureDesc {
            name: "signature",
            groups: [None, Some(layout), None],
            data,
        })
        .unwrap();
    let outputs = plain(Format::Rgba16Float);
    let pipeline = d.create_pipelines(&[screen(signature, &outputs)]).unwrap()[0];
    let out = d.create_texture(&color()).unwrap();
    Reader {
        out,
        target: target(d, out),
        group,
        pipeline,
    }
}
fn plain(format: Format) -> Outputs {
    Outputs {
        colors: vec![format],
        depth: None,
        samples: 1,
        inputs: vec![],
    }
}
fn screen(signature: Signature, outputs: &Outputs) -> PipelineDesc<'_> {
    PipelineDesc {
        name: "screen",
        signature,
        vertex: SHADER,
        fragment: Some(SHADER),
        streams: &[],
        topology: Topology::Triangles,
        cull: Cull::None,
        outputs,
        blends: &[None; 8][..outputs.colors.len()],
        depth: None,
    }
}
impl Reader {
    fn draw(&self, d: &mut NullDevice, barriers: &[Barrier]) -> Result<Submission> {
        play(d, |mut c| {
            c.barriers(barriers);
            c.barriers(&[to(self.out, Access::NONE, Access::COLOR)]);
            pass(self.target, Load::Undefined, Store::Keep, |desc| {
                let mut p = c.raster(&desc);
                p.pipeline(self.pipeline);
                p.group(1, self.group);
                p.data(&[0; 16]);
                p.draw(0..3, 0..1);
                p.end()
            })
        })
    }
}
fn filled(d: &mut NullDevice, store: Store) -> Texture {
    let t = d.create_texture(&color()).unwrap();
    let target = target(d, t);
    play(d, |mut c| {
        c.barriers(&[to(t, Access::NONE, Access::COLOR)]);
        let mut c = pass(target, Load::Clear([0.; 4]), store, |desc| {
            c.raster(&desc).end()
        });
        c.barriers(&[to(t, Access::COLOR, Access::SAMPLED_FRAGMENT)]);
        c
    })
    .unwrap();
    t
}

#[test]
fn a_correct_frame_passes() {
    let mut d = device();
    let source = filled(&mut d, Store::Keep);
    let r = reader(&mut d, source);
    r.draw(&mut d, &[]).unwrap();
    let frame = d.take_frames().pop().unwrap();
    assert_eq!((frame.passes[0].draws, frame.passes[0].elements), (1, 3));
    assert_eq!(
        (frame.passes[0].loaded, frame.passes[0].stored),
        (0, 64 * 64 * 8)
    );
}

#[test]
fn the_portable_limits_hold() {
    let mut d = device();
    let color = TextureUse::COLOR | TextureUse::SAMPLED;
    let depth = TextureUse::DEPTH | TextureUse::SAMPLED;
    assert!(
        message(d.create_texture(&texture(Format::Rgba16Unorm, 8, color))).contains("Rgba16Unorm")
    );
    assert!(message(d.create_texture(&texture(Format::D24Unorm, 8, depth))).contains("D24Unorm"));
    assert!(
        message(d.create_texture(&texture(Format::D16Unorm, 6144, depth))).contains("texture_side")
    );
    let mut deep = texture(Format::Rgba8Unorm, 8, TextureUse::SAMPLED);
    deep.layers = 257;
    assert!(message(d.create_texture(&deep)).contains("texture_layers"));

    let mut layout = |slots: &[Slot]| {
        d.create_group_layout(&GroupLayoutDesc {
            name: "layout",
            slots,
        })
    };
    let sharp = SamplerDesc {
        mips: Filter::Linear,
        anisotropy: 8,
        ..SamplerDesc::LINEAR
    };
    assert!(
        message(layout(&[Slot::new(0, PIXEL, Binding::Sampler(sharp))])).contains("anisotropy")
    );
    assert!(
        message(layout(&[Slot::new(
            0,
            PIXEL,
            Binding::Constant { size: 16400 }
        )]))
        .contains("constant_range")
    );
    let input = Binding::PixelInput {
        input: 4,
        sample: Sample::Float,
    };
    assert!(message(layout(&[Slot::new(0, PIXEL, input)])).contains("stage_pixel_inputs"));

    let storage: Vec<Slot> = (0..5)
        .map(|i| Slot::new(i, FULL, Binding::Storage { stride: 4 }))
        .collect();
    let many = Binding::Sampled {
        dimension: Dimension::D2,
        sample: Sample::Float,
    };
    let sampled: Vec<Slot> = (0..9).map(|i| Slot::new(i, PIXEL, many)).collect();
    let wide = [layout(&storage).unwrap(), layout(&sampled).unwrap()];
    let mut signature = |groups, data| {
        d.create_signature(&SignatureDesc {
            name: "signature",
            groups,
            data,
        })
    };
    let inline = DrawData::Inline {
        bytes: 132,
        stages: FULL,
    };
    assert!(message(signature([None; 3], inline)).contains("inline_bytes"));
    let range = DrawData::Range {
        bytes: 16388,
        stages: FULL,
    };
    assert!(message(signature([None; 3], range)).contains("constant_range"));
    let five = signature([Some(wide[0]), None, None], DrawData::None).unwrap();
    let eighteen = signature([None, Some(wide[1]), Some(wide[1])], DrawData::None).unwrap();
    let empty = signature([None; 3], DrawData::None).unwrap();

    let one = plain(Format::Rgba8Unorm);
    let many = |format, count| Outputs {
        colors: vec![format; count],
        ..plain(format)
    };
    let mut make = |desc: PipelineDesc| message(d.create_pipelines(&[desc]));
    assert!(make(screen(five, &one)).contains("stage_storage"));
    assert!(make(screen(eighteen, &one)).contains("stage_sampled"));
    let five = many(Format::Rgba8Unorm, 5);
    assert!(make(screen(empty, &five)).contains("color_attachments"));
    let wide = many(Format::Rgba32Float, 3);
    assert!(make(screen(empty, &wide)).contains("color_bytes"));
    let add = BlendOp::Add {
        src: Factor::One,
        dst: Factor::One,
    };
    let single = plain(Format::R32Float);
    let blended = PipelineDesc {
        blends: &[Some(Blend {
            color: add,
            alpha: add,
        })],
        ..screen(empty, &single)
    };
    assert!(make(blended).contains("BLEND"));
    let tested = PipelineDesc {
        depth: Some(DepthState {
            compare: Compare::Always,
            write: false,
            bias: (0, 0.),
        }),
        ..screen(empty, &one)
    };
    assert!(make(tested).contains("no depth"));
}

#[test]
fn a_read_needs_the_right_state_and_a_writer() {
    let mut d = device();
    let source = filled(&mut d, Store::Keep);
    let r = reader(&mut d, source);
    let back = to(source, Access::SAMPLED_FRAGMENT, Access::COLOR);
    assert!(message(r.draw(&mut d, &[back])).contains("not {SAMPLED_FRAGMENT}"));
    let wrong = to(source, Access::COLOR, Access::SAMPLED_FRAGMENT);
    assert!(message(r.draw(&mut d, &[wrong])).contains("not {COLOR}"));

    let dropped = filled(&mut d, Store::Discard);
    let r = reader(&mut d, dropped);
    assert!(message(r.draw(&mut d, &[])).contains("before anything wrote it"));
}

#[test]
fn a_draw_needs_everything_its_signature_names() {
    let mut d = device();
    let source = filled(&mut d, Store::Keep);
    let r = reader(&mut d, source);
    let mut attempt = |record: &dyn Fn(&mut crate::NullRaster)| {
        message(play(&mut d, |mut c| {
            c.barriers(&[to(r.out, Access::NONE, Access::COLOR)]);
            pass(r.target, Load::Undefined, Store::Keep, |desc| {
                let mut p = c.raster(&desc);
                record(&mut p);
                p.end()
            })
        }))
    };
    assert!(attempt(&|p| p.draw(0..3, 0..1)).contains("needs a pipeline"));
    assert!(
        attempt(&|p| {
            p.pipeline(r.pipeline);
            p.data(&[0; 16]);
            p.draw(0..3, 0..1)
        })
        .contains("group 1 is missing")
    );
    assert!(
        attempt(&|p| {
            p.pipeline(r.pipeline);
            p.group(1, r.group);
            p.data(&[0; 12]);
            p.draw(0..3, 0..1)
        })
        .contains("16 bytes of per-draw data")
    );
    assert!(
        attempt(&|p| {
            p.pipeline(r.pipeline);
            p.group(1, r.group);
            p.data(&[0; 16]);
            p.draw(1..4, 0..1)
        })
        .contains("from 0")
    );
    assert!(
        attempt(&|p| p.scissor(Rect {
            x: 1,
            y: 0,
            w: 64,
            h: 64
        }))
        .contains("not inside")
    );
}

#[test]
fn streams_have_to_reach() {
    let mut d = device();
    let attributes = [Attribute {
        location: 0,
        offset: 0,
        format: VertexFormat::F32x4,
    }];
    let streams = [VertexStream {
        stride: 16,
        rate: Rate::Vertex,
        attributes: &attributes,
    }];
    let signature = d
        .create_signature(&SignatureDesc {
            name: "bare",
            groups: [None; 3],
            data: DrawData::None,
        })
        .unwrap();
    let outputs = plain(Format::Rgba16Float);
    let desc = PipelineDesc {
        streams: &streams,
        ..screen(signature, &outputs)
    };
    let pipeline = d.create_pipelines(&[desc]).unwrap()[0];
    let uses = BufferUse::VERTEX | BufferUse::INDEX | BufferUse::COPY_TARGET;
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "points",
            size: 64,
            uses,
        })
        .unwrap();
    fill(&mut d, buffer, 64);
    let out = d.create_texture(&color()).unwrap();
    let target = target(&mut d, out);
    let mut attempt = |after: Access, record: &dyn Fn(&mut crate::NullRaster)| {
        let before = Access::COPY_TARGET;
        play(&mut d, |mut c| {
            c.barriers(&[
                to(out, Access::NONE, Access::COLOR),
                Barrier::Buffer {
                    buffer,
                    before,
                    after,
                },
            ]);
            pass(target, Load::Undefined, Store::Keep, |desc| {
                let mut p = c.raster(&desc);
                p.pipeline(pipeline);
                p.vertices(0, buffer, 0);
                record(&mut p);
                p.end()
            })
        })
    };
    let read = Access::VERTEX | Access::INDEX;
    assert!(message(attempt(read, &|p| p.draw(0..5, 0..1))).contains("80 are used"));
    assert!(message(attempt(Access::INDEX, &|p| p.draw(0..4, 0..1))).contains("not {VERTEX}"));
    let far = |p: &mut crate::NullRaster| {
        p.indices(buffer, 32, IndexFormat::U32);
        p.draw_indexed(0..9, 0, 0..1)
    };
    assert!(message(attempt(read, &far)).contains("68 are used"));
    attempt(read, &|p| p.draw(0..4, 0..1)).unwrap();
}

#[test]
fn shared_memory_changes_hands_in_the_open() {
    let mut d = device();
    let transient = |span| TransientDesc {
        texture: color(),
        span,
        on_tile: false,
    };
    let made = d
        .create_transients(&[transient((0, 0)), transient((1, 1))])
        .unwrap();
    assert_eq!((&made[0].shares, &made[1].shares), (&vec![1], &vec![0]));
    assert_eq!(d.bytes(), 65536);
    let targets = [
        target(&mut d, made[0].texture),
        target(&mut d, made[1].texture),
    ];
    let mut attempt = |others: Access, back: bool| {
        play(&mut d, |mut c| {
            for (i, others) in [(0, Access::NONE), (1, others)] {
                let texture = made[i].texture;
                c.barriers(&[Barrier::Begin {
                    texture,
                    before: Access::NONE,
                    others,
                    after: Access::COLOR,
                }]);
                c = pass(targets[i], Load::Undefined, Store::Keep, |desc| {
                    c.raster(&desc).end()
                })
            }
            if back {
                c.barriers(&[to(made[0].texture, Access::COLOR, Access::SAMPLED_FRAGMENT)])
            }
            c
        })
    };
    assert!(message(attempt(Access::NONE, false)).contains("still used as {COLOR}"));
    assert!(message(attempt(Access::COLOR, true)).contains("its memory was taken"));
    attempt(Access::COLOR, false).unwrap();
}

#[test]
fn dropped_commands_never_happened() {
    let mut d = device();
    let t = d.create_texture(&color()).unwrap();
    let recording = d.record().unwrap();
    let mut c = recording.commands().unwrap();
    c.barriers(&[to(t, Access::NONE, Access::COLOR)]);
    let old = c.finish();
    drop(recording);
    let recording = d.record().unwrap();
    assert!(matches!(recording.submit([old]), Err(Error::Stale(_))));
    play(&mut d, |mut c| {
        c.barriers(&[to(t, Access::NONE, Access::SAMPLED_FRAGMENT)]);
        c
    })
    .unwrap();
}

#[test]
fn a_destroyed_resource_is_stale_at_once_and_its_memory_waits() {
    let mut d = device();
    let source = filled(&mut d, Store::Keep);
    let r = reader(&mut d, source);
    let bytes = d.bytes();
    d.destroy_texture(source).unwrap();
    assert!(matches!(d.destroy_texture(source), Err(Error::Stale(_))));
    assert_eq!(d.bytes(), bytes);
    assert!(matches!(r.draw(&mut d, &[]), Err(Error::Stale(_))));
    play(&mut d, |c| c).unwrap();
    d.wait_idle().unwrap();
    assert_eq!(d.bytes(), bytes - 64 * 64 * 8);
}

#[test]
fn a_lost_device_answers_every_call_with_the_loss() {
    let mut d = device();
    let mut loader = d.loader().unwrap();
    play(&mut d, |c| c).unwrap();
    d.lose("removed");
    assert_eq!(d.record().err(), Some(Error::Lost("removed".into())));
    assert_eq!(
        loader.create_texture(&color(), Access::COLOR),
        Err(Error::Lost("removed".into()))
    );
    assert_eq!(
        d.create_texture(&color()),
        Err(Error::Lost("removed".into()))
    );
    assert_eq!(d.wait_idle(), Err(Error::Lost("removed".into())));
}

#[test]
fn pipelines_are_made_before_play() {
    let mut d = device();
    let source = filled(&mut d, Store::Keep);
    reader(&mut d, source);
    d.seal();
    let signature = d
        .create_signature(&SignatureDesc {
            name: "late",
            groups: [None; 3],
            data: DrawData::None,
        })
        .unwrap();
    let outputs = plain(Format::Rgba8Unorm);
    let late = d.create_pipelines(&[screen(signature, &outputs)]);
    if cfg!(debug_assertions) {
        assert!(matches!(late, Err(Error::Sealed(_))))
    } else {
        assert_eq!((late.unwrap().len(), d.created().late_pipelines), (1, 1))
    }
}

#[test]
fn a_surface_is_acquired_drawn_and_presented() {
    let mut d = device();
    let surface = d.create_surface(Format::Bgra8Unorm, [64, 64]).unwrap();
    let colors = [ColorView::Surface(surface)];
    let target = d
        .create_target(&TargetDesc {
            name: "screen",
            colors: &colors,
            ..Default::default()
        })
        .unwrap();
    let mut attempt = |acquire: bool, draw: bool| {
        play(&mut d, |mut c| {
            if acquire {
                assert_eq!(c.acquire(surface), Ok(Acquired::Ready))
            }
            if draw {
                c = pass(target, Load::Clear([0.; 4]), Store::Keep, |desc| {
                    c.raster(&desc).end()
                })
            }
            c
        })
    };
    assert!(message(attempt(false, true)).contains("was not acquired"));
    assert!(message(attempt(true, false)).contains("nothing drew into it"));
    attempt(true, true).unwrap();
    attempt(true, true).unwrap();
}

#[test]
fn only_new_images_end_the_targets_of_a_surface() {
    let mut d = device();
    let surface = d.create_surface(Format::Bgra8Unorm, [64, 32]).unwrap();
    let colors = [ColorView::Surface(surface)];
    let desc = TargetDesc {
        name: "screen",
        colors: &colors,
        ..Default::default()
    };
    let target = d.create_target(&desc).unwrap();
    let first = d.surface(surface).unwrap();
    let frame = |d: &mut NullDevice, target| {
        let mut answer = None;
        let done = play(d, |mut c| {
            answer = Some(c.acquire(surface).unwrap());
            if answer != Some(Acquired::Ready) {
                return c;
            }
            pass(target, Load::Clear([0.; 4]), Store::Keep, |desc| {
                c.raster(&desc).end()
            })
        });
        done.map(|_| answer.unwrap())
    };

    d.resize_surface(surface, [0, 32]).unwrap();
    assert_eq!(frame(&mut d, target), Ok(Acquired::Skip));
    d.resize_surface(surface, [64, 32]).unwrap();
    assert_eq!(d.surface(surface), Ok(first));
    assert_eq!(frame(&mut d, target), Ok(Acquired::Ready));

    d.turn_display(surface, Turn::Quarter).unwrap();
    assert_eq!(frame(&mut d, target), Ok(Acquired::Resize));
    d.resize_surface(surface, [64, 32]).unwrap();
    let turned = d.surface(surface).unwrap();
    assert_eq!((turned.size, turned.upright()), ([32, 64], [64, 32]));
    assert_ne!(turned.chain, first.chain);
    assert!(message(frame(&mut d, target)).contains("older than the images"));
    let target = d.create_target(&desc).unwrap();
    assert_eq!(frame(&mut d, target), Ok(Acquired::Ready));

    d.destroy_surface(surface).unwrap();
    assert!(matches!(d.surface(surface), Err(Error::Stale(_))))
}

fn fill(d: &mut NullDevice, buffer: Buffer, size: usize) {
    play(d, |mut c| {
        c.barriers(&[Barrier::Buffer {
            buffer,
            before: Access::NONE,
            after: Access::COPY_TARGET,
        }]);
        let mut copies = c.copies("fill", None);
        copies.write_buffer(buffer, 0, &vec![0; size]);
        copies.end()
    })
    .unwrap();
}

#[test]
fn uploads_of_all_recorders_fit_the_ring() {
    let mut d = device();
    let max = d.support().limits.upload_bytes;
    let desc = BufferDesc {
        name: "big",
        size: max * 2,
        uses: BufferUse::COPY_TARGET,
    };
    let buffer = d.create_buffer(&desc).unwrap();
    let mut attempt = |second: usize| {
        let recording = d.record().unwrap();
        let half = |first: bool, offset: u64, bytes: usize| {
            let mut c = recording.commands().unwrap();
            let before = if first {
                Access::NONE
            } else {
                Access::COPY_TARGET
            };
            c.barriers(&[Barrier::Buffer {
                buffer,
                before,
                after: Access::COPY_TARGET,
            }]);
            let mut copies = c.copies("load", None);
            copies.write_buffer(buffer, offset, &vec![0; bytes]);
            copies.end().finish()
        };
        let parts = [half(true, 0, max as usize / 2), half(false, max, second)];
        recording.submit(parts)
    };
    assert!(message(attempt(max as usize / 2 + 4)).contains("upload_bytes"));
    attempt(max as usize / 2).unwrap();
}

#[test]
fn two_threads_record_one_frame_while_a_third_loads() {
    let mut d = device();
    let source = filled(&mut d, Store::Keep);
    let r = reader(&mut d, source);
    let (other, out) = (d.create_texture(&color()).unwrap(), r.out);
    let over = target(&mut d, other);
    let mut loader = d.loader().unwrap();
    let paint = TextureDesc {
        mips: 7,
        ..texture(
            Format::Astc6x6Srgb,
            64,
            TextureUse::SAMPLED | TextureUse::COPY_TARGET,
        )
    };

    let meet = Meet::new(3);
    let recording = d.record().unwrap();
    let (first, second) = (recording.commands().unwrap(), recording.commands().unwrap());
    let (parts, loaded) = thread::scope(|s| {
        let first = s.spawn(|| {
            let mut c = first;
            c.barriers(&[to(out, Access::NONE, Access::COLOR)]);
            pass(r.target, Load::Undefined, Store::Keep, |desc| {
                let mut p = c.raster(&desc);
                meet.wait();
                p.pipeline(r.pipeline);
                p.group(1, r.group);
                p.data(&[0; 16]);
                p.draw(0..3, 0..1);
                meet.wait();
                p.end().finish()
            })
        });
        let second = s.spawn(|| {
            let mut c = second;
            c.barriers(&[
                to(out, Access::COLOR, Access::SAMPLED_FRAGMENT),
                to(other, Access::NONE, Access::COLOR),
            ]);
            pass(over, Load::Clear([0.; 4]), Store::Keep, |desc| {
                let p = c.raster(&desc);
                meet.wait();
                meet.wait();
                p.end().finish()
            })
        });
        let third = s.spawn(|| {
            meet.wait();
            let texture = loader
                .create_texture(&paint, Access::SAMPLED_FRAGMENT)
                .unwrap();
            for mip in 0..paint.mips {
                let size = paint.mip_size(mip);
                let bytes = vec![0; paint.format.bytes(size) as usize];
                let to = NewPart {
                    texture,
                    mip,
                    layer: 0,
                    origin: [0, 0],
                };
                loader
                    .write_texture(to, size, paint.format.row_bytes(size[0]), &bytes)
                    .unwrap();
            }
            meet.wait();
            loader.finish().unwrap()
        });
        let second = second.join().unwrap();
        ([first.join().unwrap(), second], third.join().unwrap())
    });
    recording.submit(parts).unwrap();
    let frame = d.take_frames().pop().unwrap();
    assert_eq!(
        frame.passes.iter().map(|p| p.draws).collect::<Vec<_>>(),
        [1, 0]
    );

    assert!(d.ready(&loaded).unwrap());
    let adopted = d.adopt(loaded).unwrap();
    let r = reader(&mut d, adopted.textures[0]);
    r.draw(&mut d, &[]).unwrap();
}

#[test]
fn parts_run_in_the_order_of_the_submission() {
    let mut d = device();
    let t = d.create_texture(&color()).unwrap();
    let recording = d.record().unwrap();
    let one = |before, after| {
        let mut c = recording.commands().unwrap();
        c.barriers(&[to(t, before, after)]);
        c.finish()
    };
    let late = one(Access::COLOR, Access::SAMPLED_FRAGMENT);
    let early = one(Access::NONE, Access::COLOR);
    assert!(message(recording.submit([late, early])).contains("not {COLOR}"));
}

#[test]
fn what_a_pass_wrote_needs_a_barrier() {
    let mut d = device();
    let t = d.create_texture(&color()).unwrap();
    let target = target(&mut d, t);
    let mut attempt = |between: &[Barrier]| {
        play(&mut d, |mut c| {
            c.barriers(&[to(t, Access::NONE, Access::COLOR)]);
            let mut c = pass(target, Load::Clear([0.; 4]), Store::Keep, |desc| {
                c.raster(&desc).end()
            });
            if !between.is_empty() {
                c.barriers(between)
            }
            pass(target, Load::Keep, Store::Keep, |desc| {
                c.raster(&desc).end()
            })
        })
    };
    let again = to(t, Access::COLOR, Access::COLOR);
    let read = to(t, Access::SAMPLED_FRAGMENT, Access::SAMPLED_FRAGMENT);
    assert!(message(attempt(&[])).contains("no barrier followed"));
    assert!(
        message(attempt(&[
            to(t, Access::COLOR, Access::SAMPLED_FRAGMENT),
            read
        ]))
        .contains("is already in")
    );
    attempt(&[again]).unwrap();
}

#[test]
fn a_loader_hands_over_only_what_is_complete() {
    let mut d = device();
    let mut loader = d.loader().unwrap();
    let uses = BufferUse::VERTEX | BufferUse::COPY_TARGET;
    let desc = BufferDesc {
        name: "mesh",
        size: 8,
        uses,
    };
    let mesh = loader.create_buffer(&desc, Access::VERTEX).unwrap();
    assert!(message(loader.finish()).contains("mesh was not filled"));
    loader.write_buffer(mesh, 0, &[0; 8]).unwrap();
    assert!(message(loader.create_buffer(&desc, Access::INDEX)).contains("not made for"));
    let loaded = loader.finish().unwrap();
    assert!(matches!(device().adopt(loaded), Err(Error::Stale(_))));
    assert!(matches!(
        loader.write_buffer(mesh, 0, &[0; 8]),
        Err(Error::Stale(_))
    ));
    assert_eq!(d.adopt(loader.finish().unwrap()), Ok(Adopted::default()));
}

#[test]
fn compressed_blocks_are_copied_whole() {
    let mut d = device();
    let uses = TextureUse::SAMPLED | TextureUse::COPY_TARGET;
    assert!(message(d.create_texture(&texture(Format::Bc7Srgb, 64, uses))).contains("Bc7Srgb"));
    let t = d
        .create_texture(&texture(Format::Astc8x5Srgb, 64, uses))
        .unwrap();
    let mut attempt = |origin: [u32; 2], size: [u32; 2], bytes: usize| {
        play(&mut d, |mut c| {
            c.barriers(&[to(t, Access::NONE, Access::COPY_TARGET)]);
            let mut copies = c.copies("load", None);
            copies.write_texture(
                TexturePart {
                    origin,
                    ..TexturePart::whole(t)
                },
                size,
                size[0] / 8 * 16,
                &vec![0; bytes],
            );
            copies.end()
        })
    };
    assert!(message(attempt([0, 0], [12, 5], 32)).contains("cuts blocks"));
    assert!(message(attempt([0, 3], [8, 5], 16)).contains("cuts blocks"));
    assert!(message(attempt([0, 0], [64, 64], 1600)).contains("1664 bytes in 13 rows"));
    attempt([0, 60], [64, 4], 128).unwrap();
}

#[test]
fn samples_are_resolved_at_the_end_of_the_pass() {
    let mut d = device();
    let many = |format| TextureDesc {
        samples: 4,
        ..texture(format, 64, TextureUse::COLOR)
    };
    assert!(
        message(d.create_texture(&TextureDesc {
            samples: 8,
            ..color()
        }))
        .contains("8 samples")
    );
    assert!(message(d.create_texture(&many(Format::Rgba32Float))).contains("Rgba32Float with 4"));
    assert!(
        message(d.create_texture(&TextureDesc {
            samples: 4,
            ..color()
        }))
        .contains("flat attachment")
    );
    let (soft, flat) = (
        d.create_texture(&many(Format::Rgba16Float)).unwrap(),
        d.create_texture(&color()).unwrap(),
    );
    let window = d.create_surface(Format::Rgba16Float, [64; 2]).unwrap();
    let view = |texture| ColorView::Texture {
        texture,
        mip: 0,
        layer: 0,
    };
    let mut make = |colors: &[ColorView], resolves: &[Option<ColorView>]| {
        d.create_target(&TargetDesc {
            name: "soft",
            colors,
            resolves,
            ..Default::default()
        })
    };
    assert!(message(make(&[view(soft), view(flat)], &[])).contains("x1, the target"));
    assert!(message(make(&[view(flat)], &[Some(view(flat))])).contains("does not resolve"));
    let onto = [Some(ColorView::Surface(window))];
    assert!(message(make(&[view(soft)], &onto)).contains("only drawn into"));
    let target = make(&[view(soft)], &[Some(view(flat))]).unwrap();
    let mut attempt = |after: Access| {
        play(&mut d, |mut c| {
            c.barriers(&[
                to(soft, Access::NONE, Access::COLOR),
                to(flat, Access::NONE, after),
            ]);
            let mut c = pass(target, Load::Clear([0.; 4]), Store::Discard, |desc| {
                c.raster(&desc).end()
            });
            c.barriers(&[to(flat, after, Access::SAMPLED_FRAGMENT)]);
            c
        })
    };
    assert!(message(attempt(Access::COLOR)).contains("not {RESOLVE}"));
    attempt(Access::RESOLVE).unwrap();
    assert_eq!(d.take_frames().pop().unwrap().passes[0].stored, 64 * 64 * 8);
    reader(&mut d, flat).draw(&mut d, &[]).unwrap();
}

#[test]
fn a_cube_is_seen_as_a_cube() {
    let mut d = device();
    let uses = TextureUse::DEPTH | TextureUse::SAMPLED;
    let cube = TextureDesc {
        shape: Shape::Cube,
        layers: 6,
        ..texture(Format::D16Unorm, 16, uses)
    };
    assert!(message(d.create_texture(&TextureDesc { layers: 5, ..cube })).contains("six layers"));
    assert!(
        message(d.create_texture(&TextureDesc {
            size: [16, 8],
            ..cube
        }))
        .contains("square")
    );
    let flat = d
        .create_texture(&TextureDesc {
            shape: Shape::Flat,
            ..cube
        })
        .unwrap();
    let volume = texture(
        Format::Rgba8Snorm,
        32,
        TextureUse::SAMPLED | TextureUse::COPY_TARGET,
    );
    let volume = TextureDesc {
        shape: Shape::Volume { depth: 32 },
        ..volume
    };
    assert_eq!(volume.bytes(), 32 * 32 * 32 * 4);
    let volume_made = d.create_texture(&volume).unwrap();
    let made = d.create_texture(&cube).unwrap();
    let mut see = |texture, desc: &TextureDesc, dimension| {
        let sample = if desc.format.is_depth() {
            Sample::Depth
        } else {
            Sample::Filtered
        };
        let slots = [Slot::new(0, PIXEL, Binding::Sampled { dimension, sample })];
        let layout = d
            .create_group_layout(&GroupLayoutDesc {
                name: "layout",
                slots: &slots,
            })
            .unwrap();
        let view = TextureView {
            dimension,
            ..TextureView::full(texture, desc)
        };
        let bound = [Bound {
            register: 0,
            resource: Resource::Texture(view),
        }];
        d.create_group(&GroupDesc {
            name: "group",
            layout,
            bound: &bound,
        })
    };
    assert!(message(see(flat, &cube, Dimension::Cube)).contains("is Flat"));
    assert!(message(see(volume_made, &volume, Dimension::D2Array)).contains("is Volume"));
    see(made, &cube, Dimension::Cube).unwrap();
    see(made, &cube, Dimension::D2Array).unwrap();
    see(volume_made, &volume, Dimension::D3).unwrap();
}

#[test]
fn compute_writes_what_a_draw_reads() {
    let mut d = device();
    let write = Slot::new(0, Stages::COMPUTE, Binding::StorageWrite { stride: 4 });
    let seen = Slot {
        stages: FULL,
        ..write
    };
    assert!(
        message(d.create_group_layout(&GroupLayoutDesc {
            name: "l",
            slots: &[seen]
        }))
        .contains("only the compute")
    );
    let layout = d
        .create_group_layout(&GroupLayoutDesc {
            name: "layout",
            slots: &[write],
        })
        .unwrap();
    let groups = [None, Some(layout), None];
    let signature = d
        .create_signature(&SignatureDesc {
            name: "s",
            groups,
            data: DrawData::None,
        })
        .unwrap();
    let mut make = |group_size| {
        d.create_compute_pipelines(&[ComputePipelineDesc {
            name: "pose",
            signature,
            shader: SHADER,
            group_size,
        }])
    };
    assert!(message(make([16, 16, 1])).contains("compute_threads"));
    assert!(message(make([1, 1, 65])).contains("compute_group_size"));
    let pose = make([128, 1, 1]).unwrap()[0];

    let uses =
        BufferUse::STORAGE_WRITE | BufferUse::VERTEX | BufferUse::INDIRECT | BufferUse::COPY_SOURCE;
    let size = 256;
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "posed",
            size,
            uses,
        })
        .unwrap();
    let bound = [Bound {
        register: 0,
        resource: Resource::StorageWrite(BufferRange {
            buffer,
            offset: 0,
            size,
        }),
    }];
    let group = d
        .create_group(&GroupDesc {
            name: "group",
            layout,
            bound: &bound,
        })
        .unwrap();

    let attributes = [Attribute {
        location: 0,
        offset: 0,
        format: VertexFormat::Snorm16x4,
    }];
    let streams = [VertexStream {
        stride: 8,
        rate: Rate::Vertex,
        attributes: &attributes,
    }];
    let bare = d
        .create_signature(&SignatureDesc {
            name: "bare",
            groups: [None; 3],
            data: DrawData::None,
        })
        .unwrap();
    let outputs = plain(Format::Rgba16Float);
    let pipeline = d
        .create_pipelines(&[PipelineDesc {
            streams: &streams,
            ..screen(bare, &outputs)
        }])
        .unwrap()[0];
    let out = d.create_texture(&color()).unwrap();
    let target = target(&mut d, out);

    let written = Access::STORAGE_WRITE;
    let mut attempt = |groups: u32, second: Option<Barrier>, after: Access| {
        play(&mut d, |mut c| {
            c.barriers(&[
                Barrier::Buffer {
                    buffer,
                    before: Access::NONE,
                    after: written,
                },
                to(out, Access::NONE, Access::COLOR),
            ]);
            for between in [None, second] {
                if let Some(b) = between {
                    c.barriers(&[b])
                }
                let mut p = c.compute("pose", None);
                p.pipeline(pose);
                p.group(1, group);
                p.dispatch([groups, 1, 1]);
                p.dispatch([1, 1, 1]);
                c = p.end()
            }
            c.barriers(&[Barrier::Buffer {
                buffer,
                before: written,
                after,
            }]);
            pass(target, Load::Undefined, Store::Keep, |desc| {
                let mut p = c.raster(&desc);
                p.pipeline(pipeline);
                p.vertices(0, buffer, 0);
                p.draw(0..30, 0..1);
                p.draw_indirect(buffer, 128, 2);
                p.end()
            })
        })
    };
    let again = Some(Barrier::Buffer {
        buffer,
        before: written,
        after: written,
    });
    let read = Access::VERTEX | Access::INDIRECT;
    assert!(message(attempt(1, None, read)).contains("no barrier followed"));
    assert!(message(attempt(65536, again, read)).contains("compute_groups"));
    assert!(message(attempt(1, again, Access::VERTEX)).contains("not {INDIRECT}"));
    attempt(1, again, read).unwrap();
    let frame = d.take_frames().pop().unwrap();
    assert_eq!(
        frame
            .passes
            .iter()
            .map(|p| (p.work, p.draws))
            .collect::<Vec<_>>(),
        [(Work::Compute, 2), (Work::Compute, 2), (Work::Raster, 3)]
    );
}

#[test]
fn indirect_commands_from_the_cpu_are_checked_like_direct_ones() {
    let mut support = PORTABLE_D32;
    let mut attempt = |first: bool, args: DrawArgs| {
        support.caps.indirect_first_instance = first;
        let mut d = NullDevice::new(Config {
            support: support.clone(),
            in_flight: 1,
            keep_bytes: false,
        })
        .unwrap();
        let bare = d
            .create_signature(&SignatureDesc {
                name: "bare",
                groups: [None; 3],
                data: DrawData::None,
            })
            .unwrap();
        let outputs = plain(Format::Rgba16Float);
        let pipeline = d.create_pipelines(&[screen(bare, &outputs)]).unwrap()[0];
        let out = d.create_texture(&color()).unwrap();
        let target = target(&mut d, out);
        let mut loader = d.loader().unwrap();
        let desc = BufferDesc {
            name: "args",
            size: 32,
            uses: BufferUse::INDIRECT | BufferUse::COPY_TARGET,
        };
        let new = loader.create_buffer(&desc, Access::INDIRECT).unwrap();
        let bytes: Vec<u8> = args.words().iter().flat_map(|w| w.to_le_bytes()).collect();
        loader.write_buffer(new, 16, &bytes).unwrap();
        let loaded = loader.finish().unwrap();
        let args = d.adopt(loaded).unwrap().buffers[0];
        play(&mut d, |mut c| {
            c.barriers(&[to(out, Access::NONE, Access::COLOR)]);
            pass(target, Load::Undefined, Store::Keep, |desc| {
                let mut p = c.raster(&desc);
                p.pipeline(pipeline);
                p.draw_indirect(args, 16, 1);
                p.end()
            })
        })
        .map(|_| d.take_frames().pop().unwrap().passes[0].elements)
    };
    let plain = DrawArgs {
        vertices: 3,
        instances: 2,
        first_vertex: 0,
        first_instance: 0,
    };
    assert_eq!(attempt(false, plain), Ok(6));
    assert!(
        message(attempt(
            false,
            DrawArgs {
                first_instance: 5,
                ..plain
            }
        ))
        .contains("starts at instance 5")
    );
    assert_eq!(
        attempt(
            true,
            DrawArgs {
                first_instance: 5,
                ..plain
            }
        ),
        Ok(6)
    );
    assert!(
        message(attempt(
            true,
            DrawArgs {
                first_vertex: 3,
                ..plain
            }
        ))
        .contains("from 0")
    );
}

#[test]
fn captured_bytes_arrive_with_their_submission() {
    let mut d = device();
    let desc = TextureDesc {
        uses: color().uses | TextureUse::COPY_SOURCE,
        ..color()
    };
    let t = d.create_texture(&desc).unwrap();
    let target = target(&mut d, t);
    let mut taken = None;
    play(&mut d, |mut c| {
        c.barriers(&[to(t, Access::NONE, Access::COLOR)]);
        let mut c = pass(target, Load::Clear([0.; 4]), Store::Keep, |desc| {
            c.raster(&desc).end()
        });
        c.barriers(&[to(t, Access::COLOR, Access::COPY_SOURCE)]);
        let mut copies = c.copies("capture", None);
        taken = Some(
            copies
                .read_texture(TexturePart::whole(t), [64, 64])
                .unwrap(),
        );
        copies.end()
    })
    .unwrap();
    let taken = taken.unwrap();
    assert_eq!(d.read(taken), Ok(None));
    d.wait_idle().unwrap();
    assert_eq!(d.read(taken).unwrap().unwrap().len(), 64 * 64 * 8);
    assert!(matches!(d.read(taken), Err(Error::Stale(_))));
}

#[test]
fn an_image_in_a_buffer_is_aligned() {
    let mut d = NullDevice::new(Config {
        support: PORTABLE_D32,
        in_flight: 1,
        keep_bytes: false,
    })
    .unwrap();
    let uses = TextureUse::SAMPLED | TextureUse::COPY_TARGET;
    let desc = TextureDesc::flat("picture", Format::Rgba8Unorm, [64, 64], uses);
    let texture = d.create_texture(&desc).unwrap();
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "texels",
            size: 1 << 16,
            uses: BufferUse::COPY_SOURCE | BufferUse::COPY_TARGET,
        })
        .unwrap();
    let mut attempt = |offset, row_bytes| {
        let r = d.record().unwrap();
        let mut c = r.commands().unwrap();
        c.barriers(&[
            Barrier::Buffer {
                buffer,
                before: Access::NONE,
                after: Access::COPY_TARGET,
            },
            Barrier::Texture {
                texture,
                mips: (0, 1),
                layers: (0, 1),
                before: Access::NONE,
                after: Access::COPY_TARGET,
            },
        ]);
        let mut copies = c.copies("send", None);
        copies.write_buffer(buffer, 0, &vec![0; 1 << 16]);
        c = copies.end();
        c.barriers(&[Barrier::Buffer {
            buffer,
            before: Access::COPY_TARGET,
            after: Access::COPY_SOURCE,
        }]);
        let mut copies = c.copies("unpack", None);
        let from = BufferImage {
            buffer,
            offset,
            row_bytes,
        };
        copies.unpack_texture(from, TexturePart::whole(texture), [64, 64]);
        let done = copies.end().finish();
        r.submit([done]).map(|_| ())
    };
    attempt(512, 256).unwrap();
    assert!(attempt(256, 256).is_err());
    assert!(attempt(512, 260).is_err());
    assert!(attempt((1 << 16) - 512, 256).is_err());
}

#[test]
fn copies_of_one_pass_write_no_place_twice() {
    let mut d = NullDevice::new(Config {
        support: PORTABLE_D32,
        in_flight: 1,
        keep_bytes: false,
    })
    .unwrap();
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "buffer",
            size: 64,
            uses: BufferUse::COPY_TARGET,
        })
        .unwrap();
    let desc = TextureDesc::flat(
        "picture",
        Format::Rgba8Unorm,
        [8; 2],
        TextureUse::COPY_TARGET,
    );
    let texture = d.create_texture(&desc).unwrap();
    let mut attempt = |offset, origin| {
        let r = d.record().unwrap();
        let mut c = r.commands().unwrap();
        c.barriers(&[
            Barrier::Buffer {
                buffer,
                before: Access::NONE,
                after: Access::COPY_TARGET,
            },
            Barrier::Texture {
                texture,
                mips: (0, 1),
                layers: (0, 1),
                before: Access::NONE,
                after: Access::COPY_TARGET,
            },
        ]);
        let mut copies = c.copies("send", None);
        copies.write_buffer(buffer, 0, &[0; 32]);
        copies.write_buffer(buffer, offset, &[0; 32]);
        for origin in [[0, 0], origin] {
            let to = TexturePart {
                origin,
                ..TexturePart::whole(texture)
            };
            copies.write_texture(to, [4; 2], 16, &[0; 64])
        }
        let done = copies.end().finish();
        r.submit([done]).map(|_| ())
    };
    attempt(32, [4, 0]).unwrap();
    assert!(attempt(28, [4, 0]).is_err());
    assert!(attempt(32, [3, 3]).is_err());
}

#[test]
fn an_image_holds_something_once_copies_cover_all_of_it() {
    let mut d = device();
    let uses = TextureUse::COPY_TARGET | TextureUse::COPY_SOURCE;
    let flat = TextureDesc::flat("picture", Format::Rgba8Unorm, [8; 2], uses);
    let volume = TextureDesc {
        shape: Shape::Volume { depth: 2 },
        size: [4; 2],
        ..flat
    };
    let mut attempt = |desc: &TextureDesc, places: &[(u32, [u32; 2])]| {
        let texture = d.create_texture(desc).unwrap();
        play(&mut d, |mut c| {
            c.barriers(&[to(texture, Access::NONE, Access::COPY_TARGET)]);
            let mut copies = c.copies("send", None);
            for &(layer, origin) in places {
                let part = TexturePart {
                    layer,
                    origin,
                    ..TexturePart::whole(texture)
                };
                copies.write_texture(part, [4; 2], 16, &[0; 64])
            }
            let mut c = copies.end();
            c.barriers(&[to(texture, Access::COPY_TARGET, Access::COPY_SOURCE)]);
            let mut copies = c.copies("read", None);
            let _ = copies.read_texture(TexturePart::whole(texture), [4; 2]);
            copies.end()
        })
    };
    let quarters = [[0, 0], [4, 0], [0, 4], [4, 4]].map(|origin| (0, origin));
    attempt(&flat, &quarters).unwrap();
    assert!(message(attempt(&flat, &quarters[3..])).contains("before anything wrote it"));
    let slices = [0, 1].map(|layer| (layer, [0, 0]));
    attempt(&volume, &slices).unwrap();
    assert!(message(attempt(&volume, &slices[1..])).contains("before anything wrote it"));
}

#[test]
fn a_loader_writes_a_mip_whole_or_not_at_all() {
    let d = NullDevice::new(Config {
        support: PORTABLE_D32,
        in_flight: 1,
        keep_bytes: false,
    })
    .unwrap();
    let desc = TextureDesc {
        mips: 2,
        ..TextureDesc::flat("picture", Format::Rgba8Unorm, [64, 64], TextureUse::SAMPLED)
    };
    let attempt = |rows: u32| {
        let mut loader = d.loader().unwrap();
        let texture = loader
            .create_texture(&desc, Access::SAMPLED_FRAGMENT)
            .unwrap();
        let part = NewPart {
            texture,
            mip: 0,
            layer: 0,
            origin: [0, 0],
        };
        let bytes = vec![0; rows as usize * 256];
        loader
            .write_texture(part, [64, rows], 256, &bytes)
            .and_then(|()| loader.finish())
            .map(|_| ())
    };
    attempt(64).unwrap();
    assert!(attempt(32).is_err())
}

#[test]
fn a_storage_range_starts_at_a_whole_element() {
    let mut d = NullDevice::new(Config {
        support: PORTABLE_D32,
        in_flight: 1,
        keep_bytes: false,
    })
    .unwrap();
    let slot = Slot::new(0, Stages::VERTEX, Binding::Storage { stride: 96 });
    let layout = d
        .create_group_layout(&GroupLayoutDesc {
            name: "rows",
            slots: &[slot],
        })
        .unwrap();
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "rows",
            size: 4096,
            uses: BufferUse::STORAGE | BufferUse::COPY_TARGET,
        })
        .unwrap();
    let mut attempt = |offset| {
        let range = BufferRange {
            buffer,
            offset,
            size: 96,
        };
        d.create_group(&GroupDesc {
            name: "rows",
            layout,
            bound: &[Bound {
                register: 0,
                resource: Resource::Storage(range),
            }],
        })
    };
    attempt(768).unwrap();
    assert!(attempt(256).is_err())
}

#[test]
fn only_what_fits_writes_a_texture() {
    let mut d = device();
    let (rgba, word, step) = (Format::Rgba8Unorm, Format::R32Uint, Stages::COMPUTE);
    let write = |dimension, format, read| Binding::TextureWrite {
        dimension,
        format,
        read,
    };
    let flat = |format, read| write(Dimension::D2, format, read);
    let mut layout = |slots: &[Slot]| {
        d.create_group_layout(&GroupLayoutDesc {
            name: "layout",
            slots,
        })
    };
    let mut refused = |stages, binding| message(layout(&[Slot::new(0, stages, binding)]));
    assert!(refused(PIXEL, flat(rgba, false)).contains("only the compute stage"));
    assert!(refused(step, write(Dimension::Cube, rgba, false)).contains("by its layers"));
    let never = [
        Format::Rgba8Srgb,
        Format::Bgra8Unorm,
        Format::Astc4x4Unorm,
        Format::D32Float,
        Format::Rg32Float,
    ];
    for format in never {
        assert!(refused(step, flat(format, false)).contains("STORAGE"))
    }
    assert!(refused(step, flat(rgba, true)).contains("STORAGE_READ"));
    let five: Vec<Slot> = (0..5)
        .map(|i| Slot::new(i, step, flat(rgba, false)))
        .collect();
    let five = layout(&five).unwrap();
    let layouts =
        [flat(rgba, false), flat(word, true)].map(|b| layout(&[Slot::new(0, step, b)]).unwrap());
    let mut pipeline = |layout| {
        let signature = d.create_signature(&SignatureDesc {
            name: "s",
            groups: [Some(layout), None, None],
            data: DrawData::None,
        });
        d.create_compute_pipelines(&[ComputePipelineDesc {
            name: "write",
            signature: signature?,
            shader: SHADER,
            group_size: [8, 8, 1],
        }])
    };
    assert!(message(pipeline(five)).contains("stage_storage_textures"));
    let pipelines = layouts.map(|l| pipeline(l).unwrap()[0]);

    let (written, seen) = (TextureUse::STORAGE_WRITE, TextureUse::SAMPLED);
    let mut make = |desc: TextureDesc| d.create_texture(&desc);
    assert!(message(make(texture(Format::Rgba8Srgb, 8, written))).contains("STORAGE"));
    let samples = TextureDesc {
        samples: 4,
        ..texture(rgba, 8, written | TextureUse::COLOR)
    };
    assert!(message(make(samples)).contains("multisampled"));
    let chain = TextureDesc {
        mips: 2,
        ..texture(rgba, 8, written | seen)
    };
    let chain = make(chain).unwrap();
    let words = make(texture(word, 8, written | seen)).unwrap();
    let plain = make(texture(rgba, 8, seen)).unwrap();
    let layered = TextureDesc {
        layers: 2,
        ..texture(rgba, 8, written)
    };
    let layered = make(layered).unwrap();
    let mut group = |layout, view| {
        d.create_group(&GroupDesc {
            name: "group",
            layout,
            bound: &[Bound {
                register: 0,
                resource: Resource::TextureWrite(view),
            }],
        })
    };
    let all = [plain, words, chain].map(TextureView::plain);
    assert!(message(group(layouts[0], all[0])).contains("does not take"));
    assert!(message(group(layouts[0], all[1])).contains("does not take"));
    let both = TextureView {
        mips: (0, 2),
        ..all[2]
    };
    assert!(message(group(layouts[0], both)).contains("one mip"));
    let second = TextureView {
        layers: (1, 1),
        ..TextureView::plain(layered)
    };
    assert!(message(group(layouts[0], second)).contains("not TextureView"));
    let good = [all[2], all[1]];
    let groups = [0, 1].map(|i| group(layouts[i], good[i]).unwrap());

    let open = Access::STORAGE_WRITE;
    let mut run = |which: &[usize], barriers: &[Barrier], after: &[Barrier]| {
        play(&mut d, |mut c| {
            c.barriers(barriers);
            for &i in which {
                let mut p = c.compute("write", None);
                p.pipeline(pipelines[i]);
                p.group(0, groups[i]);
                p.dispatch([1, 1, 1]);
                c = p.end()
            }
            c.barriers(after);
            c
        })
    };
    let begin = [chain, words].map(|t| to(t, Access::NONE, open));
    assert!(message(run(&[0], &[], &[])).contains("not {STORAGE_WRITE}"));
    assert!(message(run(&[0, 0], &begin, &[])).contains("no barrier followed"));
    assert!(message(run(&[1], &begin, &[])).contains("before anything wrote it"));
    let wrong = Access::STORAGE_WRITE | Access::SAMPLED_COMPUTE;
    assert!(message(run(&[], &[to(chain, Access::NONE, wrong)], &[])).contains("cannot be in"));
    assert!(message(run(&[], &[to(plain, Access::NONE, open)], &[])).contains("was not made for"));
    run(&[0], &begin, &[to(chain, open, Access::SAMPLED_COMPUTE)]).unwrap();
}

#[test]
fn native_calls_keep_to_what_they_were_given() {
    let mut d = device();
    let (outside, step) = (Access::EXTERNAL, Access::SAMPLED_COMPUTE);
    let picture = TextureUse::SAMPLED | TextureUse::COLOR;
    let made = d.create_texture(&texture(Format::Rgba8Unorm, 8, picture));
    let made = made.unwrap();
    let mut run = |before: &[Barrier], after: &[Barrier]| {
        play(&mut d, |mut c| {
            c.barriers(before);
            c.native("native", None);
            c.barriers(after);
            c
        })
    };
    let begin = to(made, Access::NONE, outside);
    let mixed = to(made, Access::NONE, outside | step);
    assert!(message(run(&[mixed], &[])).contains("cannot be in"));
    run(&[begin], &[to(made, outside, outside)]).unwrap();
    run(&[], &[to(made, outside, step)]).unwrap();
    let frame = d.take_frames().pop().unwrap();
    assert_eq!(frame.passes[0].work, Work::Native);

    let layout = d.create_group_layout(&GroupLayoutDesc {
        name: "layout",
        slots: &[Slot::new(
            0,
            Stages::COMPUTE,
            Binding::Sampled {
                dimension: Dimension::D2,
                sample: Sample::Float,
            },
        )],
    });
    let layout = layout.unwrap();
    let signature = d.create_signature(&SignatureDesc {
        name: "s",
        groups: [Some(layout), None, None],
        data: DrawData::None,
    });
    let desc = ComputePipelineDesc {
        name: "read",
        signature: signature.unwrap(),
        shader: SHADER,
        group_size: [8, 8, 1],
    };
    let pipeline = d.create_compute_pipelines(&[desc]).unwrap()[0];
    let bound = [Bound {
        register: 0,
        resource: Resource::Texture(TextureView::plain(made)),
    }];
    let group = d.create_group(&GroupDesc {
        name: "group",
        layout,
        bound: &bound,
    });
    let group = group.unwrap();
    let mut read = |before: &[Barrier]| {
        play(&mut d, |mut c| {
            c.barriers(before);
            let mut p = c.compute("read", None);
            p.pipeline(pipeline);
            p.group(0, group);
            p.dispatch([1, 1, 1]);
            p.end()
        })
    };
    assert!(message(read(&[to(made, step, outside)])).contains("not {SAMPLED_COMPUTE}"));
    read(&[]).unwrap();
}

#[test]
fn native_draws_forget_the_pipeline() {
    let mut d = device();
    let groups = [None; 3];
    let bare = d.create_signature(&SignatureDesc {
        name: "bare",
        groups,
        data: DrawData::None,
    });
    let outputs = plain(Format::Rgba16Float);
    let pipeline = d.create_pipelines(&[screen(bare.unwrap(), &outputs)]);
    let pipeline = pipeline.unwrap()[0];
    let out = d.create_texture(&color()).unwrap();
    let target = target(&mut d, out);
    let mut attempt = |again: bool| {
        play(&mut d, |mut c| {
            c.barriers(&[to(out, Access::NONE, Access::COLOR)]);
            pass(target, Load::Undefined, Store::Keep, |desc| {
                let mut p = c.raster(&desc);
                p.pipeline(pipeline);
                p.draw(0..3, 0..1);
                p.native();
                if again {
                    p.pipeline(pipeline)
                }
                p.draw(0..3, 0..1);
                p.end()
            })
        })
        .map(|_| ())
    };
    assert!(message(attempt(false)).contains("a draw needs a pipeline"));
    attempt(true).unwrap();
}

#[test]
fn a_shader_needs_what_the_device_has() {
    let mut support = PORTABLE_D32;
    support.caps.shaders = ShaderFeatures::SUBGROUPS | ShaderFeatures::LONG;
    support.caps.subgroup_size = [4, 64];
    let small = support.both(&PORTABLE_D32);
    assert!(small.caps.shaders.is_empty() && small.caps.subgroup_size == [0; 2]);
    let mut d = NullDevice::new(Config {
        support,
        ..Config::default()
    })
    .unwrap();
    let signature = d.create_signature(&SignatureDesc {
        name: "s",
        groups: [None; 3],
        data: DrawData::None,
    });
    let signature = signature.unwrap();
    let mut compute = |needs| {
        d.create_compute_pipelines(&[ComputePipelineDesc {
            name: "count",
            signature,
            shader: Shader { needs, ..SHADER },
            group_size: [8, 1, 1],
        }])
    };
    let waves = ShaderFeatures::SUBGROUPS;
    compute(waves | ShaderFeatures::LONG).unwrap();
    let all = waves | ShaderFeatures::SHORT;
    let refused = compute(all).unwrap_err();
    assert!(matches!(refused, Error::Unsupported(_)));
    assert!(refused.to_string().contains("{SHORT}"));
    let outputs = plain(Format::Rgba16Float);
    let shader = Shader {
        needs: waves,
        ..SHADER
    };
    let desc = PipelineDesc {
        vertex: shader,
        ..screen(signature, &outputs)
    };
    assert!(message(d.create_pipelines(&[desc])).contains("only the compute stage"));
}
