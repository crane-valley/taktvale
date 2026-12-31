use crate::{
    Blob, Clear, Fault, Frame, Graph, Image, Ledger, Part, PassId, Plan, Result, Scope, Submitted,
    TextureInfo,
};
use std::{sync::Barrier as Meet, thread};
use taktvale_gpu::*;
use taktvale_gpu_null::{Config, NullCommands, NullDevice, NullRecording, Work};

const HDR: TextureInfo = TextureInfo::new(Format::Rgba16Float, [64, 32]);
const SOFT: TextureInfo = TextureInfo { samples: 4, ..HDR };
const DEPTH: TextureInfo = TextureInfo::new(Format::D16Unorm, [64, 32]);
const BLACK: Load<[f32; 4]> = Load::Clear([0.; 4]);

fn device(tile_memory: bool) -> NullDevice {
    let mut support = PORTABLE_D32;
    support.caps.tile_memory = tile_memory;
    NullDevice::new(Config {
        support,
        in_flight: 2,
        keep_bytes: false,
    })
    .unwrap()
}
fn compile(g: Graph) -> Result<Plan> {
    Plan::compile(g, &mut device(false))
}
fn refused(g: Graph) -> Fault {
    let mut d = device(false);
    let made = d.created();
    let fault = Plan::compile(g, &mut d).err().expect("a refusal");
    assert_eq!(d.created(), made);
    fault
}
fn undefined(pass: &str, resource: &str) -> Fault {
    Fault::UndefinedRead {
        pass: pass.into(),
        resource: resource.into(),
    }
}

struct Player {
    plan: Plan,
    ledger: Ledger,
    pipelines: Vec<Option<Pipeline>>,
    groups: Vec<[Option<Group>; 2]>,
}

impl Player {
    fn new(
        d: &mut NullDevice,
        graph: Graph,
        ledger: Ledger,
        reads: &[(PassId, Image, Stages)],
    ) -> Result<Self> {
        let count = graph.passes.len();
        let mut inputs = vec![vec![]; count];
        for (i, pass) in graph.passes.iter().enumerate() {
            for (n, r) in pass.inputs.iter().enumerate() {
                inputs[i].extend(r.map(|resource| {
                    (
                        n as u8,
                        Image {
                            resource,
                            version: 0,
                        },
                    )
                }))
            }
        }
        let plan = Plan::compile(graph, d)?;
        let (mut pipelines, mut groups) = (vec![], vec![]);
        for (i, inputs) in inputs.iter().enumerate() {
            let pass = PassId(i as u32);
            let out = plan.outputs(pass).clone();
            if out.colors.is_empty() && out.depth.is_none() {
                pipelines.push(None);
                groups.push([None; 2]);
                continue;
            }
            let (mut slots, mut seen) = (vec![], vec![]);
            let mut add = |image: Image, stages: Stages, input: Option<u8>| {
                let texture = plan.view(image, 0).unwrap();
                let sample = if depth_like(&plan, image) {
                    Sample::Depth
                } else {
                    Sample::Float
                };
                let binding = match input {
                    Some(input) => Binding::PixelInput { input, sample },
                    None => Binding::Sampled {
                        dimension: texture.dimension,
                        sample,
                    },
                };
                slots.push(Slot::new(slots.len() as u8, stages, binding));
                seen.push(image)
            };
            for (_, image, stages) in reads.iter().filter(|r| r.0 == pass) {
                add(*image, *stages, None)
            }
            for (n, image) in inputs {
                add(*image, Stages::FRAGMENT, Some(*n))
            }
            let layout = d.create_group_layout(&GroupLayoutDesc {
                name: "layout",
                slots: &slots,
            })?;
            let signature = d.create_signature(&SignatureDesc {
                name: "signature",
                groups: [None, Some(layout), None],
                data: DrawData::None,
            })?;
            let shader = Shader {
                name: "test",
                code: &[],
                needs: ShaderFeatures::NONE,
            };
            let depth = out.depth.map(|_| DepthState {
                compare: Compare::Always,
                write: false,
                bias: (0, 0.),
            });
            let desc = PipelineDesc {
                name: "pipeline",
                signature,
                vertex: shader,
                fragment: Some(shader),
                streams: &[],
                topology: Topology::Triangles,
                cull: Cull::None,
                outputs: &out,
                blends: &vec![None; out.colors.len()],
                depth,
            };
            pipelines.push(Some(d.create_pipelines(&[desc])?[0]));
            let mut both = [None; 2];
            for (side, group) in both.iter_mut().enumerate() {
                let bound: Vec<Bound> = seen
                    .iter()
                    .enumerate()
                    .map(|(n, image)| Bound {
                        register: n as u8,
                        resource: Resource::Texture(plan.view(*image, side).unwrap()),
                    })
                    .collect();
                *group = Some(d.create_group(&GroupDesc {
                    name: "group",
                    layout,
                    bound: &bound,
                })?)
            }
            groups.push(both)
        }
        Ok(Self {
            plan,
            ledger,
            pipelines,
            groups,
        })
    }
    fn play(&mut self, d: &mut NullDevice, frame: Frame) -> Result<Submitted> {
        self.play_cut(d, frame, &[])
    }
    fn play_cut(&mut self, d: &mut NullDevice, frame: Frame, cuts: &[PassId]) -> Result<Submitted> {
        let side = self.plan.side();
        let run = self.plan.start(&mut self.ledger, d.record()?, frame)?;
        let draw = |pass: PassId, scope: Scope<NullCommands>| {
            if let Scope::Raster(r) = scope {
                let i = pass.0 as usize;
                r.pipeline(self.pipelines[i].unwrap());
                r.group(1, self.groups[i][side].unwrap());
                r.draw(0..3, 0..1)
            }
            Ok(())
        };
        let parts = run.parts(cuts)?;
        let meet = Meet::new(parts.len());
        let done: Result<Vec<_>> = thread::scope(|s| {
            let work = |part: Part<NullCommands>| {
                meet.wait();
                part.record(draw)
            };
            let threads: Vec<_> = parts
                .into_iter()
                .map(|part| s.spawn(move || work(part)))
                .collect();
            threads
                .into_iter()
                .rev()
                .map(|t| t.join().unwrap())
                .collect()
        });
        run.submit(done?)
    }
}
fn depth_like(plan: &Plan, image: Image) -> bool {
    plan.items[image.resource as usize]
        .name
        .starts_with("depth")
}
fn names(d: &mut NullDevice) -> Vec<String> {
    d.take_frames()
        .pop()
        .unwrap()
        .passes
        .into_iter()
        .map(|p| p.name)
        .collect()
}

#[test]
fn a_cycle_is_rejected() {
    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
    let (x, y) = (g.transient("x", HDR), g.transient("y", HDR));
    let x = g.color(a, x, BLACK);
    let y = g.color(b, y, BLACK);
    g.sample(a, y, Stages::FRAGMENT);
    g.sample(b, x, Stages::FRAGMENT);
    assert_eq!(refused(g), Fault::Cycle(vec!["a".into(), "b".into()]));
}

#[test]
fn reads_of_undefined_content_are_rejected() {
    let mut g = Graph::new();
    let a = g.raster("s", "a");
    let (x, y) = (g.transient("x", HDR), g.transient("y", HDR));
    g.color(a, y, BLACK);
    g.sample(a, x, Stages::FRAGMENT);
    assert_eq!(refused(g), undefined("a", "x"));

    let mut g = Graph::new();
    let a = g.raster("s", "a");
    let x = g.transient("x", HDR);
    g.color(a, x, Load::Keep);
    assert_eq!(refused(g), undefined("a", "x"));

    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
    g.optional(a);
    let (x, y) = (g.transient("x", HDR), g.transient("y", HDR));
    let x = g.color(a, x, BLACK);
    g.color(b, y, BLACK);
    g.sample(b, x, Stages::FRAGMENT);
    assert_eq!(refused(g), undefined("b", "x"));
}

#[test]
fn a_pass_may_read_what_another_of_its_name_wrote() {
    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "same"), g.raster("s", "same"));
    let (x, y) = (g.transient("x", HDR), g.transient("y", HDR));
    let x = g.color(a, x, BLACK);
    g.color(b, y, BLACK);
    g.sample(b, x, Stages::FRAGMENT);
    compile(g).unwrap();
}

#[test]
fn a_read_whose_only_writer_is_off_is_rejected_by_the_frame() {
    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
    g.optional(a);
    g.optional(b);
    let (x, y) = (g.transient("x", HDR), g.transient("y", HDR));
    let x = g.color(a, x, BLACK);
    g.color(b, y, BLACK);
    g.sample(b, x, Stages::FRAGMENT);
    let mut d = device(false);
    let mut p = Player::new(&mut d, g, Ledger::default(), &[(b, x, Stages::FRAGMENT)]).unwrap();
    let mut frame = p.plan.frame();
    frame.enable(a, false);
    assert_eq!(p.play(&mut d, frame), Err(undefined("b", "x")));
    let frame = p.plan.frame();
    p.play(&mut d, frame).unwrap();
}

#[test]
fn conflicting_writes_are_rejected() {
    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
    let x = g.transient("x", HDR);
    g.color(a, x, BLACK);
    g.color(b, x, BLACK);
    assert_eq!(
        refused(g),
        Fault::WriteConflict {
            resource: "x".into(),
            passes: ["a".into(), "b".into()]
        }
    );

    let conflict = Fault::PassConflict {
        pass: "b".into(),
        resource: "x".into(),
    };
    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
    let x = g.transient("x", HDR);
    let x = g.color(a, x, BLACK);
    g.sample(b, x, Stages::FRAGMENT);
    g.color(b, x, Load::Keep);
    assert_eq!(refused(g), conflict);

    let depth_twice = || {
        let mut g = Graph::new();
        let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
        let (x, y) = (g.transient("x", DEPTH), g.transient("y", HDR));
        let x = g.depth(a, x, 0, Load::Clear(0.));
        g.color(b, y, BLACK);
        g.depth_test(b, x, 0);
        g.sample(b, x, Stages::FRAGMENT);
        g
    };
    assert_eq!(refused(depth_twice()), conflict);
    let mut support = PORTABLE_D32;
    support.caps.sampled_depth_attachment = true;
    Plan::compile(
        depth_twice(),
        &mut NullDevice::new(Config {
            support,
            in_flight: 1,
            keep_bytes: false,
        })
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn other_mistakes_are_rejected() {
    let small = TextureInfo {
        size: [32, 32],
        ..HDR
    };
    let mut g = Graph::new();
    let a = g.raster("s", "a");
    let (x, y) = (g.transient("x", HDR), g.transient("y", small));
    g.color(a, x, BLACK);
    g.color(a, y, BLACK);
    assert_eq!(
        refused(g),
        Fault::Extent {
            pass: "a".into(),
            resource: "y".into()
        }
    );

    let misuse = |build: &dyn Fn(&mut Graph)| {
        let mut g = Graph::new();
        build(&mut g);
        assert!(matches!(refused(g), Fault::Misuse(_)))
    };
    misuse(&|g| {
        g.raster("s", "nothing to draw into");
    });
    misuse(&|g| {
        g.transient("unused", HDR);
    });
    misuse(&|g| {
        let (before, _) = g.history("h", HDR);
        let a = g.raster("s", "a");
        g.color(a, before, BLACK);
    });
    misuse(&|g| {
        let (a, x) = (g.copies("s", "a"), g.transient("x", HDR));
        g.color(a, x, BLACK);
    });
    misuse(&|g| {
        let (a, x) = (g.raster("s", "a"), g.transient("x", DEPTH));
        g.depth(a, x, 1, Load::Clear(0.));
    });
}

#[test]
fn a_device_error_leaves_nothing_behind() {
    let mut d = device(false);
    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
    let x = g.transient("x", HDR);
    let y = g.transient(
        "y",
        TextureInfo {
            format: Format::Rgba16Unorm,
            ..HDR
        },
    );
    g.color(a, x, BLACK);
    g.color(b, y, BLACK);
    assert!(matches!(
        Plan::compile(g, &mut d),
        Err(Fault::Device(Error::Unsupported(_)))
    ));
    d.wait_idle().unwrap();
    d.record().unwrap().submit([]).unwrap();
    d.wait_idle().unwrap();
    assert_eq!(d.bytes(), 0);
}

#[test]
fn order_follows_the_uses_then_the_declaration() {
    let mut g = Graph::new();
    let [last, first, free] = ["last", "first", "free"].map(|n| g.raster("s", n));
    let [x, y, z] = ["x", "y", "z"].map(|n| g.transient(n, HDR));
    let x = g.color(first, x, BLACK);
    g.color(last, y, BLACK);
    g.sample(last, x, Stages::FRAGMENT);
    g.color(free, z, BLACK);
    assert_eq!(
        compile(g).unwrap().order().collect::<Vec<_>>(),
        [first, last, free]
    );
}

#[test]
fn a_reader_of_the_old_content_runs_before_the_next_writer() {
    let mut g = Graph::new();
    let [over, make, read] = ["over", "make", "read"].map(|n| g.raster("s", n));
    let [x, y] = ["x", "y"].map(|n| g.transient(n, HDR));
    let x = g.color(make, x, BLACK);
    g.color(over, x, Load::Keep);
    g.color(read, y, BLACK);
    g.sample(read, x, Stages::FRAGMENT);
    assert_eq!(
        compile(g).unwrap().order().collect::<Vec<_>>(),
        [make, read, over]
    );
}

#[test]
fn only_what_is_read_later_is_stored() {
    let mut d = device(false);
    let mut g = Graph::new();
    let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
    let [x, y] = ["x", "y"].map(|n| g.transient(n, HDR));
    let z = g.transient("depth", DEPTH);
    let x = g.color(a, x, BLACK);
    g.depth(a, z, 0, Load::Clear(0.));
    g.color(b, y, Load::Undefined);
    g.sample(b, x, Stages::FRAGMENT);
    let mut p = Player::new(&mut d, g, Ledger::default(), &[(b, x, Stages::FRAGMENT)]).unwrap();
    for _ in 0..3 {
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
        let f = d.take_frames().pop().unwrap();
        let stored: Vec<u64> = f.passes.iter().map(|p| p.stored).collect();
        assert_eq!(stored, [64 * 32 * 8, 0]);
        assert_eq!(f.passes.iter().map(|p| p.loaded).sum::<u64>(), 0)
    }
}

#[test]
fn reads_share_one_barrier() {
    for (sampled, barriers) in [(Stages::FRAGMENT, 4), (Stages::VERTEX, 5)] {
        let mut d = device(false);
        let mut g = Graph::new();
        let [a, b, c] = ["a", "b", "c"].map(|n| g.raster("s", n));
        let [x, y, z] = ["x", "y", "z"].map(|n| g.transient(n, HDR));
        let x = g.color(a, x, BLACK);
        g.color(b, y, BLACK);
        g.color(c, z, BLACK);
        g.sample(b, x, sampled);
        g.pixel(c, x, 0);
        let mut p = Player::new(&mut d, g, Ledger::default(), &[(b, x, sampled)]).unwrap();
        for _ in 0..3 {
            let frame = p.plan.frame();
            p.play(&mut d, frame).unwrap();
            assert_eq!(d.take_frames().pop().unwrap().barriers, barriers)
        }
    }
}

#[test]
fn passes_that_wait_for_nothing_new_do_not_stop() {
    let mut g = Graph::new();
    let first = g.raster("s", "first");
    let x = g.transient("x", HDR);
    let x = g.color(first, x, BLACK);
    let mut reads = vec![];
    for name in ["a", "b", "c"] {
        let pass = g.raster("s", name);
        let to = g.transient(name, HDR);
        g.sample(pass, x, Stages::FRAGMENT);
        let to = g.color(pass, to, BLACK);
        reads.push((pass, x, Stages::FRAGMENT));
        reads.push((PassId(4), to, Stages::FRAGMENT))
    }
    let last = g.raster("s", "last");
    for (_, image, stages) in reads.iter().filter(|r| r.0 == last) {
        g.sample(last, *image, *stages)
    }
    let y = g.transient("y", HDR);
    g.color(last, y, BLACK);
    let mut d = device(false);
    let mut p = Player::new(&mut d, g, Ledger::default(), &reads).unwrap();
    let frame = p.plan.frame();
    p.play(&mut d, frame).unwrap();
    let frame = d.take_frames().pop().unwrap();
    assert_eq!((frame.passes.len(), frame.stops), (5, 3))
}

#[test]
fn transients_share_memory_when_their_lives_do_not_meet() {
    let mut d = device(false);
    let mut g = Graph::new();
    let mut last = g.transient("t0", HDR);
    let first = g.raster("s", "p0");
    last = g.color(first, last, BLACK);
    let mut reads = vec![];
    for i in 1..5 {
        let pass = g.raster("s", &format!("p{i}"));
        g.sample(pass, last, Stages::FRAGMENT);
        reads.push((pass, last, Stages::FRAGMENT));
        let next = g.transient(&format!("t{i}"), HDR);
        last = g.color(pass, next, BLACK)
    }
    let mut p = Player::new(&mut d, g, Ledger::default(), &reads).unwrap();
    assert_eq!(d.bytes(), 2 * 65536);
    for _ in 0..3 {
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
    }
}

#[test]
fn history_swaps_clears_once_and_forgets_on_reset() {
    let mut d = device(false);
    let mut g = Graph::new();
    let a = g.raster("s", "a");
    let (before, now) = g.history("h", HDR);
    g.color(a, now, Load::Undefined);
    g.sample(a, before, Stages::FRAGMENT);
    let mut p = Player::new(
        &mut d,
        g,
        Ledger::default(),
        &[(a, before, Stages::FRAGMENT)],
    )
    .unwrap();
    assert_eq!(p.plan.texture(now, 0), p.plan.texture(before, 1));
    let mut seen = vec![];
    for i in 0..6 {
        if i == 3 {
            p.plan.reset_history()
        }
        seen.push(p.plan.has_history());
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
        seen.push(names(&mut d).len() == 2)
    }
    let (cleared, plain) = ([false, true], [true, false]);
    assert_eq!(
        seen,
        [cleared, plain, plain, cleared, plain, plain].concat()
    );
}

fn shadow(d: &mut NullDevice, ledger: &mut Ledger) -> (Texture, TextureDesc<'static>) {
    let uses = TextureUse::DEPTH | TextureUse::SAMPLED;
    let flat = TextureDesc::flat("depth cube", Format::D16Unorm, [16, 16], uses);
    let desc = TextureDesc {
        shape: Shape::Cube,
        layers: 6,
        ..flat
    };
    let texture = d.create_texture(&desc).unwrap();
    ledger.add_texture(texture, &desc);
    (texture, desc)
}

#[test]
fn kept_content_outlives_the_frame_and_the_plan() {
    let mut d = device(false);
    let mut ledger = Ledger::default();
    let (cube, desc) = shadow(&mut d, &mut ledger);
    let declare = |size: [u32; 2]| {
        let mut g = Graph::new();
        let mut map = g.kept(cube, &desc, Some(Clear::Depth(0.)));
        let mut faces = vec![];
        for layer in 0..6 {
            let pass = g.raster("shadow", &format!("face {layer}"));
            g.optional(pass);
            map = g.depth(pass, map, layer, Load::Clear(0.));
            faces.push(pass)
        }
        let light = g.raster("light", "light");
        let out = g.transient("out", TextureInfo { size, ..HDR });
        g.color(light, out, BLACK);
        g.sample(light, map, Stages::FRAGMENT);
        (g, faces, [(light, map, Stages::FRAGMENT)])
    };
    let (g, faces, reads) = declare([64, 32]);
    let mut p = Player::new(&mut d, g, ledger, &reads).unwrap();
    let only = |p: &mut Player, d: &mut NullDevice, faces: &[PassId], on: &[usize]| {
        let mut frame = p.plan.frame();
        for (i, face) in faces.iter().enumerate() {
            frame.enable(*face, on.contains(&i))
        }
        p.play(d, frame).unwrap();
        let f = d.take_frames().pop().unwrap();
        (f.passes.len(), f.barriers)
    };
    assert_eq!(only(&mut p, &mut d, &faces, &[2]).0, 7);
    assert_eq!(only(&mut p, &mut d, &faces, &[]).0, 1);
    assert_eq!(only(&mut p, &mut d, &faces, &[4]), (2, 3));

    let (g, faces, reads) = declare([32, 32]);
    let Player { plan, ledger, .. } = p;
    plan.destroy(&mut d).unwrap();
    let mut p = Player::new(&mut d, g, ledger, &reads).unwrap();
    assert_eq!(only(&mut p, &mut d, &faces, &[]).0, 1);
}

#[test]
fn a_dropped_frame_changes_nothing() {
    let mut d = device(false);
    let mut ledger = Ledger::default();
    let (cube, desc) = shadow(&mut d, &mut ledger);
    let mut g = Graph::new();
    let map = g.kept(cube, &desc, None);
    let a = g.raster("s", "a");
    g.depth(a, map, 3, Load::Clear(0.));
    let mut p = Player::new(&mut d, g, ledger, &[]).unwrap();
    let frame = p.plan.frame();
    let run = p
        .plan
        .start(&mut p.ledger, d.record().unwrap(), frame)
        .unwrap();
    let part = run.parts(&[]).unwrap().pop().unwrap();
    part.record(|_, _| Ok(())).unwrap();
    assert!(matches!(run.submit([]), Err(Fault::Misuse(_))));
    assert_eq!(p.plan.side(), 0);
    for _ in 0..2 {
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
    }
}

#[test]
fn passes_into_the_same_target_join_on_a_tile_gpu() {
    let play = |tile: bool| {
        let mut d = device(tile);
        let mut g = Graph::new();
        let [a, light, mist, fire] = ["a", "light", "mist", "fire"].map(|n| g.raster("s", n));
        g.optional(mist);
        let [x, lit] = ["x", "lit"].map(|n| g.transient(n, HDR));
        let out = g.raster("s", "out");
        let end = g.transient("end", HDR);
        let x = g.color(a, x, BLACK);
        let mut lit = g.color(light, lit, Load::Undefined);
        for pass in [mist, fire] {
            lit = g.color(pass, lit, Load::Keep);
            g.pixel(pass, x, 1)
        }
        g.color(out, end, Load::Undefined);
        g.sample(out, lit, Stages::FRAGMENT);
        let mut p = Player::new(
            &mut d,
            g,
            Ledger::default(),
            &[(out, lit, Stages::FRAGMENT)],
        )
        .unwrap();
        let mut seen = vec![];
        for on in [true, false] {
            let mut frame = p.plan.frame();
            frame.enable(mist, on);
            p.play(&mut d, frame).unwrap();
            let f = d.take_frames().pop().unwrap();
            let draws: Vec<u32> = f.passes.iter().map(|p| p.draws).collect();
            seen.push((draws, f.traffic() / (64 * 32 * 8)))
        }
        seen
    };
    assert_eq!(
        play(false),
        [(vec![1, 1, 1, 1, 1], 6), (vec![1, 1, 1, 1], 4)]
    );
    assert_eq!(play(true), [(vec![1, 3, 1], 2), (vec![1, 2, 1], 2)]);
}

#[test]
fn a_missing_surface_skips_only_the_passes_that_draw_into_it() {
    let mut d = device(false);
    let surface = d.create_surface(Format::Rgba8Unorm, HDR.size).unwrap();
    let mut g = Graph::new();
    let [a, b, c] = ["a", "b", "c"].map(|n| g.raster("s", n));
    let x = g.transient("x", HDR);
    let screen = g.surface("screen", surface, d.surface(surface).unwrap());
    let x = g.color(a, x, BLACK);
    let screen = g.color(b, screen, Load::Undefined);
    g.sample(b, x, Stages::FRAGMENT);
    g.color(c, screen, Load::Keep);
    let mut p = Player::new(&mut d, g, Ledger::default(), &[(b, x, Stages::FRAGMENT)]).unwrap();
    for state in [
        Acquired::Ready,
        Acquired::Skip,
        Acquired::Resize,
        Acquired::Ready,
    ] {
        d.set_surface(surface, state).unwrap();
        let frame = p.plan.frame();
        assert_eq!(p.play(&mut d, frame).unwrap().surface, Some(state));
        let drawn = if state == Acquired::Ready {
            vec!["a", "b", "c"]
        } else {
            vec!["a"]
        };
        assert_eq!(names(&mut d), drawn)
    }
}

#[test]
fn a_surface_is_renewed_after_a_try_that_failed() {
    let mut d = device(false);
    let surface = d.create_surface(Format::Rgba8Unorm, HDR.size).unwrap();
    let mut g = Graph::new();
    let a = g.raster("s", "a");
    let screen = g.surface("screen", surface, d.surface(surface).unwrap());
    let depth = g.transient("depth", DEPTH);
    g.color(a, screen, BLACK);
    g.depth(a, depth, 0, Load::Clear(0.));
    let mut p = Player::new(&mut d, g, Ledger::default(), &[]).unwrap();
    d.resize_surface(surface, [32, 32]).unwrap();
    assert!(p.plan.renew_surface(&mut d).is_err());
    d.resize_surface(surface, HDR.size).unwrap();
    p.plan.renew_surface(&mut d).unwrap();
    let frame = p.plan.frame();
    p.play(&mut d, frame).unwrap();
}

#[test]
fn a_cut_never_parts_the_passes_of_a_surface() {
    let mut d = device(false);
    let surface = d.create_surface(Format::Rgba8Unorm, HDR.size).unwrap();
    let mut g = Graph::new();
    let passes = ["a", "b", "c", "d", "e"].map(|n| g.raster("s", n));
    let [a, b, c, second, e] = passes;
    let screen = g.surface("screen", surface, d.surface(surface).unwrap());
    let [x, y, z] = ["x", "y", "z"].map(|n| g.transient(n, HDR));
    g.color(a, x, BLACK);
    let screen = g.color(b, screen, BLACK);
    g.color(c, y, BLACK);
    g.color(second, screen, Load::Keep);
    g.color(e, z, BLACK);
    let mut plan = Plan::compile(g, &mut d).unwrap();
    for cut in passes {
        let (mut ledger, frame) = (Ledger::default(), plan.frame());
        let run = plan.start(&mut ledger, d.record().unwrap(), frame).unwrap();
        let mut parts = run.parts(&[cut]).unwrap();
        parts.reverse();
        let done: Result<Vec<_>> = parts.into_iter().map(|p| p.record(|_, _| Ok(()))).collect();
        let submitted = run.submit(done.unwrap()).unwrap();
        assert_eq!(submitted.surface, Some(Acquired::Ready));
        assert_eq!(names(&mut d), ["a", "b", "c", "d", "e"])
    }
}

#[test]
fn every_mip_of_a_kept_texture_has_its_first_clear() {
    let mut d = device(false);
    let desc = TextureDesc {
        mips: 3,
        layers: 2,
        ..TextureDesc::flat(
            "kept",
            Format::Rgba8Unorm,
            [8, 8],
            TextureUse::COLOR | TextureUse::SAMPLED,
        )
    };
    let texture = d.create_texture(&desc).unwrap();
    let mut ledger = Ledger::default();
    ledger.add_texture(texture, &desc);
    let mut g = Graph::new();
    let kept = g.kept(texture, &desc, Some(Clear::Color([1.; 4])));
    let (read, out) = (g.raster("s", "read"), g.transient("out", HDR));
    g.color(read, out, BLACK);
    g.sample(read, kept, Stages::FRAGMENT);
    let mut p = Player::new(&mut d, g, ledger, &[(read, kept, Stages::FRAGMENT)]).unwrap();
    for wiped in [6, 0] {
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
        assert_eq!(names(&mut d).len(), wiped + 1)
    }
}

#[test]
fn a_pass_reads_one_resource_in_several_ways() {
    let mut support = PORTABLE_D32;
    support.caps.sampled_depth_attachment = true;
    let mut d = NullDevice::new(Config {
        support,
        in_flight: 2,
        keep_bytes: false,
    })
    .unwrap();
    let build = |stages| {
        let mut g = Graph::new();
        let (a, b) = (g.raster("s", "a"), g.raster("s", "b"));
        let (x, y) = (g.transient("depth", DEPTH), g.transient("y", HDR));
        let x = g.depth(a, x, 0, Load::Clear(0.));
        g.color(b, y, BLACK);
        g.depth_test(b, x, 0);
        g.sample(b, x, stages);
        (g, [(b, x, stages)])
    };
    let (g, reads) = build(Stages::FRAGMENT);
    let mut p = Player::new(&mut d, g, Ledger::default(), &reads).unwrap();
    for _ in 0..2 {
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
    }
    let (g, _) = build(Stages::VERTEX);
    assert_eq!(
        Plan::compile(g, &mut d).err(),
        Some(Fault::PassConflict {
            pass: "b".into(),
            resource: "depth".into()
        })
    );
}

#[test]
fn copies_and_a_part_of_a_target() {
    let mut d = device(false);
    let mut ledger = Ledger::default();
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "rows",
            size: 64,
            uses: BufferUse::CONSTANT | BufferUse::COPY_TARGET,
        })
        .unwrap();
    ledger.add_buffer(buffer);
    let (cube, desc) = shadow(&mut d, &mut ledger);
    let mut g = Graph::new();
    let rows = g.buffer("rows", buffer);
    let map = g.kept(cube, &desc, Some(Clear::Depth(0.)));
    let load = g.copies("load", "load");
    let rows = g.write_buffer(load, rows);
    let patch = g.raster("s", "patch");
    g.depth(patch, map, 0, Load::Keep);
    g.read_buffer(patch, rows, Access::CONSTANT);
    let [x, y] = ["x", "y"].map(|n| g.transient(n, HDR));
    let (make, copy) = (g.raster("s", "make"), g.copies("s", "copy"));
    let x = g.color(make, x, BLACK);
    g.copy_from(copy, x);
    g.copy_into(copy, y);
    let mut plan = Plan::compile(g, &mut d).unwrap();
    let area = Rect {
        x: 4,
        y: 4,
        w: 8,
        h: 8,
    };
    for i in 0..3 {
        let mut frame = plan.frame();
        frame.area(patch, area);
        let from = TexturePart::whole(plan.texture(x, 0).unwrap());
        let to = TexturePart::whole(plan.texture(y, 0).unwrap());
        let run = plan.start(&mut ledger, d.record().unwrap(), frame).unwrap();
        let part = run.parts(&[]).unwrap().pop().unwrap();
        let done = part.record(|pass, scope| {
            if let Scope::Copies(c) = scope {
                if pass == load {
                    c.write_buffer(buffer, 0, &[1; 64])
                } else {
                    c.copy_texture(from, to, HDR.size)
                }
            }
            Ok(())
        });
        run.submit([done.unwrap()]).unwrap();
        let f = d.take_frames().pop().unwrap();
        let at = f.passes.iter().position(|p| p.name == "patch").unwrap();
        assert_eq!(
            (at, f.passes[at].loaded),
            (if i == 0 { 2 } else { 1 }, 8 * 8 * 2)
        );
        assert_eq!(
            f.passes.iter().filter(|p| p.work == Work::Copies).count(),
            2
        )
    }
}

#[test]
fn copies_into_a_part_keep_what_was_there() {
    let mut d = device(false);
    let uses = TextureUse::COLOR | TextureUse::COPY_TARGET;
    let desc = TextureDesc::flat("kept", HDR.format, HDR.size, uses);
    for drawn in [true, false] {
        let texture = d.create_texture(&desc).unwrap();
        let mut ledger = Ledger::default();
        ledger.add_texture(texture, &desc);
        let mut g = Graph::new();
        let mut kept = g.kept(texture, &desc, Some(Clear::Color([0.; 4])));
        if drawn {
            let draw = g.raster("s", "draw");
            kept = g.color(draw, kept, BLACK)
        }
        let patch = g.copies("s", "patch");
        g.copy_part_into(patch, kept);
        let mut p = Player::new(&mut d, g, ledger, &[]).unwrap();
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
        let f = d.take_frames().pop().unwrap();
        let stored: Vec<u64> = f.passes.iter().map(|p| p.stored).collect();
        assert_eq!(stored, [64 * 32 * 8, 0])
    }
}

#[test]
fn a_larger_buffer_takes_the_place_of_the_old_one() {
    let mut d = device(false);
    let make = |d: &mut NullDevice, ledger: &mut Ledger, size| {
        let desc = BufferDesc {
            name: "rows",
            size,
            uses: BufferUse::VERTEX | BufferUse::COPY_TARGET,
        };
        let buffer = d.create_buffer(&desc).unwrap();
        ledger.add_buffer(buffer);
        buffer
    };
    let mut ledger = Ledger::default();
    let small = make(&mut d, &mut ledger, 64);
    let mut g = Graph::new();
    let (load, draw) = (g.copies("s", "load"), g.raster("s", "draw"));
    let rows = g.buffer("rows", small);
    let rows = g.write_buffer(load, rows);
    g.read_buffer(draw, rows, Access::VERTEX);
    let (before, now) = g.history("h", HDR);
    g.color(draw, now, Load::Undefined);
    g.sample(draw, before, Stages::FRAGMENT);
    let reads = [(draw, before, Stages::FRAGMENT)];
    let mut p = Player::new(&mut d, g, ledger, &reads).unwrap();
    let play = |p: &mut Player, d: &mut NullDevice| {
        for _ in 0..2 {
            let frame = p.plan.frame();
            p.play(d, frame).unwrap();
        }
    };
    play(&mut p, &mut d);

    let large = make(&mut d, &mut p.ledger, 128);
    p.plan.replace_buffer(rows, large).unwrap();
    p.ledger.forget_buffer(small);
    d.destroy_buffer(small).unwrap();
    assert!(p.plan.has_history());
    play(&mut p, &mut d);

    for resource in [now.resource, 99] {
        let blob = Blob { resource, ..rows };
        let refused = p.plan.replace_buffer(blob, large);
        assert!(matches!(refused, Err(Fault::Misuse(_))))
    }
}

#[test]
fn a_plan_that_lost_a_texture_destroys_the_rest() {
    let mut d = device(false);
    let mut g = Graph::new();
    let a = g.raster("s", "a");
    let (before, now) = g.history("h", HDR);
    g.color(a, now, BLACK);
    g.sample(a, before, Stages::FRAGMENT);
    let plan = Plan::compile(g, &mut d).unwrap();
    d.destroy_texture(plan.texture(now, 0).unwrap()).unwrap();
    assert!(matches!(
        plan.destroy(&mut d),
        Err(Fault::Device(Error::Stale(_)))
    ));
    d.record().unwrap().submit([]).unwrap();
    d.wait_idle().unwrap();
    assert_eq!(d.bytes(), 0)
}

#[test]
fn what_compute_writes_reaches_the_draw() {
    let mut d = device(true);
    let mut ledger = Ledger::default();
    let uses =
        BufferUse::STORAGE_WRITE | BufferUse::STORAGE | BufferUse::VERTEX | BufferUse::INDIRECT;
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "posed",
            size: 256,
            uses,
        })
        .unwrap();
    ledger.add_buffer(buffer);
    let mut g = Graph::new();
    let posed = g.buffer("posed", buffer);
    let (pose, settle, draw) = (
        g.compute("pose", "pose"),
        g.compute("pose", "settle"),
        g.raster("s", "draw"),
    );
    let posed = g.write_storage(pose, posed);
    let posed = g.write_storage(settle, posed);
    let x = g.transient("x", HDR);
    let x = g.color(draw, x, BLACK);
    g.read_buffer(draw, posed, Access::VERTEX);
    let (last, end) = (g.raster("s", "last"), g.transient("end", HDR));
    g.color(last, end, BLACK);
    g.sample(last, x, Stages::FRAGMENT);
    g.read_buffer(last, posed, Access::INDIRECT);
    let mut plan = Plan::compile(g, &mut d).unwrap();

    let slots = [Slot::new(
        0,
        Stages::COMPUTE,
        Binding::StorageWrite { stride: 4 },
    )];
    let layout = d
        .create_group_layout(&GroupLayoutDesc {
            name: "layout",
            slots: &slots,
        })
        .unwrap();
    let groups = [Some(layout), None, None];
    let signature = d
        .create_signature(&SignatureDesc {
            name: "s",
            groups,
            data: DrawData::None,
        })
        .unwrap();
    let shader = Shader {
        name: "test",
        code: &[],
        needs: ShaderFeatures::NONE,
    };
    let desc = ComputePipelineDesc {
        name: "pose",
        signature,
        shader,
        group_size: [64, 1, 1],
    };
    let pipeline = d.create_compute_pipelines(&[desc]).unwrap()[0];
    let whole = Resource::StorageWrite(BufferRange {
        buffer,
        offset: 0,
        size: 256,
    });
    let bound = [Bound {
        register: 0,
        resource: whole,
    }];
    let group = d
        .create_group(&GroupDesc {
            name: "group",
            layout,
            bound: &bound,
        })
        .unwrap();
    for _ in 0..2 {
        let frame = plan.frame();
        let run = plan.start(&mut ledger, d.record().unwrap(), frame).unwrap();
        let part = run.parts(&[]).unwrap().pop().unwrap();
        let done = part.record(|_, scope| {
            if let Scope::Compute(c) = scope {
                c.pipeline(pipeline);
                c.group(0, group);
                c.dispatch([4, 1, 1])
            }
            Ok(())
        });
        run.submit([done.unwrap()]).unwrap();
        assert_eq!(d.take_frames().pop().unwrap().barriers, 6)
    }
    let mut g = Graph::new();
    let posed = g.buffer("posed", buffer);
    let pose = g.compute("pose", "pose");
    g.read_buffer(pose, posed, Access::VERTEX);
    assert!(matches!(refused(g), Fault::Misuse(_)));
}

#[test]
fn a_buffer_that_nothing_wrote_is_not_read() {
    let mut d = device(false);
    let mut ledger = Ledger::default();
    let buffer = d
        .create_buffer(&BufferDesc {
            name: "rows",
            size: 64,
            uses: BufferUse::CONSTANT,
        })
        .unwrap();
    ledger.add_buffer(buffer);
    let mut g = Graph::new();
    let (a, x, rows) = (
        g.raster("s", "a"),
        g.transient("x", HDR),
        g.buffer("rows", buffer),
    );
    g.color(a, x, BLACK);
    g.read_buffer(a, rows, Access::CONSTANT);
    let mut p = Player::new(&mut d, g, ledger, &[]).unwrap();
    let frame = p.plan.frame();
    assert_eq!(p.play(&mut d, frame), Err(undefined("a", "rows")));
}

#[test]
fn samples_are_resolved_and_not_stored() {
    let play = |tile: bool| {
        let mut d = device(tile);
        let mut g = Graph::new();
        let [solid, glass, read] = ["solid", "glass", "read"].map(|n| g.raster("s", n));
        let (soft, x, y) = (
            g.transient("soft", SOFT),
            g.transient("x", HDR),
            g.transient("y", HDR),
        );
        let depth = g.transient(
            "depth",
            TextureInfo {
                samples: 4,
                ..DEPTH
            },
        );
        let soft = g.color(solid, soft, BLACK);
        let depth = g.depth(solid, depth, 0, Load::Clear(0.));
        let (_, x) = g.color_resolved(glass, soft, Load::Keep, x);
        g.depth(glass, depth, 0, Load::Keep);
        g.color(read, y, BLACK);
        g.sample(read, x, Stages::FRAGMENT);
        let mut p =
            Player::new(&mut d, g, Ledger::default(), &[(read, x, Stages::FRAGMENT)]).unwrap();
        let frame = p.plan.frame();
        p.play(&mut d, frame).unwrap();
        let f = d.take_frames().pop().unwrap();
        (f.passes.len(), f.traffic() / (64 * 32))
    };
    assert_eq!(play(false), (3, 2 * 4 * (8 + 2) + 8));
    assert_eq!(play(true), (2, 8));

    let mut g = Graph::new();
    let (a, x, y) = (
        g.raster("s", "a"),
        g.transient("x", HDR),
        g.transient("y", HDR),
    );
    g.color_resolved(a, x, BLACK, y);
    assert_eq!(
        refused(g),
        Fault::Extent {
            pass: "a".into(),
            resource: "y".into()
        }
    );
}

#[test]
fn threads_record_parts_of_one_frame() {
    let mut d = device(true);
    let mut g = Graph::new();
    let mut last = g.transient("t0", HDR);
    let mut passes = vec![g.raster("s", "p0")];
    last = g.color(passes[0], last, BLACK);
    let mut reads = vec![];
    for i in 1..6 {
        let pass = g.raster("s", &format!("p{i}"));
        g.sample(pass, last, Stages::FRAGMENT);
        reads.push((pass, last, Stages::FRAGMENT));
        let next = g.transient(&format!("t{i}"), HDR);
        last = g.color(pass, next, BLACK);
        passes.push(pass)
    }
    let over = g.raster("s", "over");
    g.color(over, last, Load::Keep);
    let mut p = Player::new(&mut d, g, Ledger::default(), &reads).unwrap();
    let mut frames = vec![];
    for cuts in [vec![], vec![passes[3]], vec![passes[4], passes[1], over]] {
        let frame = p.plan.frame();
        p.play_cut(&mut d, frame, &cuts).unwrap();
        frames.push(taktvale_gpu_null::Frame {
            submission: Submission(0),
            ..d.take_frames().pop().unwrap()
        });
    }
    frames[0].created = Created::default();
    assert_eq!(frames[0], frames[1]);
    assert_eq!(frames[0], frames[2]);
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}

#[test]
fn whatever_the_graph_accepts_the_device_accepts() {
    let mut dice = Dice(7);
    let (mut played, mut turned_down) = (0, 0);
    for round in 0..1500 {
        let mut d = device(round % 2 == 0);
        let mut ledger = Ledger::default();
        let (cube, desc) = shadow(&mut d, &mut ledger);
        let mut g = Graph::new();
        let mut map = g.kept(cube, &desc, Some(Clear::Depth(0.)));
        let (before, mut now) = g.history("h", HDR);
        let (mut images, mut written): (Vec<Image>, Vec<bool>) = (0..5)
            .map(|i| (g.transient(&format!("t{i}"), HDR), false))
            .unzip();
        let mut passes = vec![];
        let mut reads = vec![];
        for i in 0..2 + dice.roll(9) {
            let pass = g.raster("s", &format!("p{i}"));
            if dice.roll(3) == 0 {
                g.optional(pass);
                passes.push(pass)
            }
            if dice.roll(6) == 0 {
                let load = if dice.roll(2) == 0 {
                    Load::Keep
                } else {
                    Load::Clear(0.)
                };
                map = g.depth(pass, map, dice.roll(6) as u32, load);
                continue;
            }
            let out = dice.roll(6);
            let load = [Load::Keep, Load::Keep, BLACK, Load::Undefined][dice.roll(4)];
            let mut inputs = 0;
            let mut read = |g: &mut Graph, dice: &mut Dice, image: Image| {
                if dice.roll(3) == 0 && inputs < 3 && image != map {
                    g.pixel(pass, image, inputs);
                    inputs += 1
                } else {
                    let stages = [Stages::VERTEX, Stages::FRAGMENT, Stages::GRAPHICS][dice.roll(3)];
                    g.sample(pass, image, stages);
                    reads.push((pass, image, stages))
                }
            };
            if dice.roll(5) == 0 {
                let soft = g.transient(&format!("soft {i}"), SOFT);
                let size = images.len();
                if out < size {
                    let first = g.raster("s", &format!("samples {i}"));
                    let soft = g.color(first, soft, BLACK);
                    images[out] = g.color_resolved(pass, soft, Load::Keep, images[out]).1;
                    written[out] = true;
                    continue;
                }
                let into = g.transient(&format!("flat {i}"), HDR);
                g.color_resolved(pass, soft, BLACK, into);
                continue;
            }
            for (n, image) in images.iter().enumerate() {
                if n != out && (written[n] || dice.roll(40) == 0) && dice.roll(3) == 0 {
                    read(&mut g, &mut dice, *image)
                }
            }
            for image in [before, map] {
                if dice.roll(4) == 0 {
                    read(&mut g, &mut dice, image)
                }
            }
            if out == 5 {
                now = g.color(pass, now, load)
            } else {
                images[out] = g.color(pass, images[out], load);
                written[out] = true
            }
        }
        for (n, image) in images.iter().enumerate() {
            if !written[n] {
                let pass = g.raster("s", &format!("fill {n}"));
                g.color(pass, *image, BLACK);
            }
        }
        let count = g.passes.len();
        let mut player = match Player::new(&mut d, g, ledger, &reads) {
            Ok(p) => p,
            Err(Fault::UndefinedRead { .. } | Fault::Misuse(_)) => {
                turned_down += 1;
                continue;
            }
            Err(e) => panic!("round {round}: {e}"),
        };
        for _ in 0..5 {
            let mut frame = player.plan.frame();
            for pass in &passes {
                frame.enable(*pass, dice.roll(3) > 0)
            }
            let cuts: Vec<PassId> = (0..dice.roll(4))
                .map(|_| PassId(dice.roll(count) as u32))
                .collect();
            match player.play_cut(&mut d, frame, &cuts) {
                Ok(_) => played += 1,
                Err(Fault::UndefinedRead { .. }) => turned_down += 1,
                Err(e) => panic!("round {round}: {e}"),
            }
        }
    }
    assert!(
        played > 1000 && turned_down > 200,
        "{played} played, {turned_down} turned down"
    );
}

#[test]
fn a_pass_reads_some_mips_and_writes_another() {
    let mut d = device(true);
    let mut ledger = Ledger::default();
    let uses = TextureUse::STORAGE_WRITE | TextureUse::SAMPLED;
    let desc = TextureDesc {
        mips: 3,
        ..TextureDesc::flat("chain", HDR.format, HDR.size, uses)
    };
    let texture = d.create_texture(&desc).unwrap();
    ledger.add_texture(texture, &desc);
    let kept = |g: &mut Graph| g.kept(texture, &desc, None);
    let step = Stages::COMPUTE;

    let mut g = Graph::new();
    let mut chain = kept(&mut g);
    for mip in 0..3 {
        let pass = g.compute("mips", "coarser");
        if mip > 0 {
            g.sample_mips(pass, chain, step, (mip - 1, 1))
        }
        chain = g.write_texture(pass, chain, mip, (0, 1), false)
    }
    let own = g.transient("own", HDR);
    let pass = g.compute("s", "fill");
    let own = g.write_texture(pass, own, 0, (0, 1), false);
    let pass = g.compute("s", "add");
    let own = g.write_texture(pass, own, 0, (0, 1), true);
    let (last, end) = (g.raster("s", "last"), g.transient("end", HDR));
    g.color(last, end, BLACK);
    g.sample(last, chain, Stages::FRAGMENT);
    g.sample(last, own, Stages::FRAGMENT);
    let mut plan = Plan::compile(g, &mut d).unwrap();

    let sampled = Binding::Sampled {
        dimension: Dimension::D2,
        sample: Sample::Float,
    };
    let written = Binding::TextureWrite {
        dimension: Dimension::D2,
        format: HDR.format,
        read: false,
    };
    let slots = [Slot::new(0, step, written), Slot::new(0, step, sampled)];
    let one = |texture, mip| TextureView {
        mips: (mip, 1),
        ..TextureView::plain(texture)
    };
    let own = plan.texture(own, 0).unwrap();
    let mut made = vec![];
    for (texture, mip) in [(texture, 0), (texture, 1), (texture, 2), (own, 0), (own, 0)] {
        let slots = &slots[..1 + usize::from(mip > 0)];
        let name = "chain";
        let layout = d
            .create_group_layout(&GroupLayoutDesc { name, slots })
            .unwrap();
        let signature = d
            .create_signature(&SignatureDesc {
                name,
                groups: [Some(layout), None, None],
                data: DrawData::None,
            })
            .unwrap();
        let desc = ComputePipelineDesc {
            name,
            signature,
            shader: Shader {
                name,
                code: &[],
                needs: ShaderFeatures::NONE,
            },
            group_size: [8, 8, 1],
        };
        let pipeline = d.create_compute_pipelines(&[desc]).unwrap()[0];
        let mut bound = vec![Bound {
            register: 0,
            resource: Resource::TextureWrite(one(texture, mip)),
        }];
        if mip > 0 {
            bound.push(Bound {
                register: 0,
                resource: Resource::Texture(one(texture, mip - 1)),
            })
        }
        let bound = &bound[..];
        let group = d
            .create_group(&GroupDesc {
                name,
                layout,
                bound,
            })
            .unwrap();
        made.push((pipeline, group))
    }
    for _ in 0..2 {
        let frame = plan.frame();
        let run = plan.start(&mut ledger, d.record().unwrap(), frame).unwrap();
        let part = run.parts(&[]).unwrap().pop().unwrap();
        let done = part.record(|pass, scope| {
            if let Scope::Compute(c) = scope {
                let (pipeline, group) = made[pass.0 as usize];
                c.pipeline(pipeline);
                c.group(0, group);
                c.dispatch([8, 8, 1])
            }
            Ok(())
        });
        run.submit([done.unwrap()]).unwrap();
        assert_eq!(d.take_frames().pop().unwrap().passes.len(), 6)
    }

    let mut g = Graph::new();
    let (pass, chain) = (g.compute("s", "both"), kept(&mut g));
    g.sample_mips(pass, chain, step, (0, 2));
    g.write_texture(pass, chain, 1, (0, 1), false);
    assert!(matches!(refused(g), Fault::PassConflict { .. }));
    let mut g = Graph::new();
    let (pass, chain) = (g.compute("s", "far"), kept(&mut g));
    g.write_texture(pass, chain, 3, (0, 1), false);
    assert!(matches!(refused(g), Fault::Misuse(_)));
    let mut g = Graph::new();
    let (pass, chain) = (g.raster("s", "drawn"), kept(&mut g));
    g.write_texture(pass, chain, 1, (0, 1), false);
    assert!(matches!(refused(g), Fault::Misuse(_)));
    let mut g = Graph::new();
    let (pass, x) = (g.compute("s", "first"), g.transient("x", HDR));
    g.write_texture(pass, x, 0, (0, 1), true);
    assert_eq!(refused(g), undefined("first", "x"));
}

struct Outside(u32);
impl Native<NullDevice> for Outside {
    fn record<'a: 'r, 'r>(&mut self, commands: &mut CommandsOf<'a, 'r, NullDevice>)
    where
        NullRecording<'a>: 'r,
    {
        commands.native("outside", None);
        self.0 += 1
    }
}

fn frame_of<D: Device>(
    d: &mut D,
    (plan, ledger): (&mut Plan, &mut Ledger),
    hook: &mut impl Native<D>,
) -> Result<Submitted> {
    let frame = plan.frame();
    let run = plan.start(ledger, d.record()?, frame)?;
    let part = run.parts(&[])?.pop().unwrap();
    let done = part.record(|_, scope| {
        if let Scope::External(commands, _) = scope {
            hook.record(commands)
        }
        Ok(())
    })?;
    run.submit([done])
}

#[test]
fn a_pass_outside_of_the_contract_stands_between_others() {
    let mut d = device(true);
    let mut ledger = Ledger::default();
    let buffer = d.create_buffer(&BufferDesc {
        name: "words",
        size: 64,
        uses: BufferUse::STORAGE_WRITE | BufferUse::VERTEX,
    });
    let buffer = buffer.unwrap();
    ledger.add_buffer(buffer);
    let mut g = Graph::new();
    let (first, out) = (g.raster("s", "first"), g.external("s", "outside"));
    let (x, y) = (g.transient("x", HDR), g.transient("y", HDR));
    let x = g.color(first, x, BLACK);
    let words = g.buffer("words", buffer);
    g.sample(out, x, Stages::COMPUTE);
    let words = g.hand_over_buffer(out, words);
    let y = g.hand_over(out, y, TextureUse::STORAGE_WRITE, false);
    let again = g.external("s", "again");
    let y = g.hand_over(again, y, TextureUse::NONE, true);
    let (last, end) = (g.raster("s", "last"), g.transient("end", HDR));
    g.color(last, end, BLACK);
    g.sample(last, y, Stages::FRAGMENT);
    g.read_buffer(last, words, Access::VERTEX);
    let mut plan = Plan::compile(g, &mut d).unwrap();
    let mut hook = Outside(0);
    for _ in 0..2 {
        frame_of(&mut d, (&mut plan, &mut ledger), &mut hook).unwrap();
        let frame = d.take_frames().pop().unwrap();
        let work: Vec<Work> = frame.passes.iter().map(|p| p.work).collect();
        assert_eq!(
            work,
            [Work::Raster, Work::Native, Work::Native, Work::Raster]
        )
    }
    assert_eq!(hook.0, 4);

    let surface = d.create_surface(Format::Rgba8Unorm, HDR.size).unwrap();
    let info = d.surface(surface).unwrap();
    let mut g = Graph::new();
    let (shown, out) = (g.surface("shown", surface, info), g.external("s", "out"));
    g.hand_over(out, shown, TextureUse::NONE, false);
    assert!(matches!(refused(g), Fault::Misuse(_)));
    let mut g = Graph::new();
    let (x, pass) = (g.transient("x", HDR), g.compute("s", "compute"));
    g.hand_over(pass, x, TextureUse::NONE, false);
    assert!(matches!(refused(g), Fault::Misuse(_)));
    let mut g = Graph::new();
    let (x, out) = (g.transient("x", HDR), g.external("s", "out"));
    g.hand_over(out, x, TextureUse::NONE, true);
    assert_eq!(refused(g), undefined("out", "x"));
}
