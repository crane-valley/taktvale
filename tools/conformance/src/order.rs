use super::*;
use std::thread;

pub fn cases<D: Device>() -> Vec<Case<D>> {
    vec![
        ("the order of commands of two threads", threads),
        ("dropped commands and recordings", dropped),
        ("stale handles", stale),
        ("destroyed while in use", retired),
        ("a surface and its size", surface),
        ("timers", timers),
        ("a sealed device", sealed),
    ]
}

fn threads<D: Device>(b: &mut Bed<D>) {
    let (picture, signature) = (b.picture(), b.bare());
    let target = b.target(picture, None);
    let look = Look::new(
        "half_vertex",
        "white_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    let white = b.pipeline(&look);
    for round in 0..8 {
        let recording = b.d.record().unwrap();
        let [first, second] = [0; 2].map(|_| recording.commands().unwrap());
        let ops = [cleared([1., 0., 0., 1.])];
        let before = if round == 0 { Access::NONE } else { GREATEST };
        let clear = move || {
            let mut c = first;
            c.barriers(&[change(picture, before, Access::COLOR)]);
            c.raster(&pass(target, &ops)).end().finish()
        };
        let draw = move || {
            let mut c = second;
            c.barriers(&[change(picture, Access::COLOR, Access::COLOR)]);
            let mut p = c.raster(&pass(target, &KEEP));
            p.pipeline(white);
            p.scissor(columns(0, 2));
            p.draw(0..3, 0..1);
            c = p.end();
            c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
            let mut c = c.copies("read", None);
            let read = c.read_texture(TexturePart::whole(picture), SIZE).unwrap();
            (c.end().finish(), read)
        };
        let ((last, read), first) = thread::scope(|s| {
            let (draw, clear) = (s.spawn(draw), s.spawn(clear));
            (draw.join().unwrap(), clear.join().unwrap())
        });
        let submission = recording.submit([first, last]).unwrap();
        b.d.wait(submission).unwrap();
        let picture = b.read(read);
        let got = [pixel(&picture, 8, 8), pixel(&picture, 40, 8)];
        assert_eq!(got, [[255; 4], [255, 0, 0, 255]])
    }
}

fn dropped<D: Device>(b: &mut Bed<D>) {
    let buffer = b.blank_buffer(4, BufferUse::COPY_TARGET | BufferUse::COPY_SOURCE);
    let before = b.d.done().unwrap();
    let lost = {
        let recording = b.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        c.barriers(&[change_buffer(buffer, Access::NONE, GREATEST)]);
        let mut c = c.copies("read", None);
        let lost = c.read_buffer(buffer, 0, 4).unwrap();
        c.end().finish();
        lost
    };
    assert_eq!(b.d.done().unwrap(), before);
    let read;
    let submission = play!(b, |c| {
        c.barriers(&[change_buffer(buffer, Access::NONE, Access::COPY_TARGET)]);
        let mut p = c.copies("write", None);
        p.write_buffer(buffer, 0, &[1, 2, 3, 4]);
        c = p.end();
        c.barriers(&[change_buffer(buffer, Access::COPY_TARGET, GREATEST)]);
        let mut c = c.copies("read", None);
        read = c.read_buffer(buffer, 0, 4).unwrap();
        c.end()
    });
    assert_eq!(submission, Submission(before.0 + 1));
    assert!(matches!(b.d.read(lost), Err(Error::Stale(_))));
    assert_eq!(b.d.read(read).unwrap().unwrap(), [1, 2, 3, 4]);
    assert!(b.d.read(read).is_err(), "read twice");
    assert_eq!(play!(b, |c| c), Submission(before.0 + 2))
}

fn stale<D: Device>(b: &mut Bed<D>) {
    let picture = b.picture();
    let target = b.target(picture, None);
    b.d.destroy_texture(picture).unwrap();
    assert!(matches!(b.d.destroy_texture(picture), Err(Error::Stale(_))));
    let desc = TargetDesc {
        name: "stale",
        colors: &[view(picture)],
        resolves: &[],
        depth: None,
        inputs: &[],
    };
    assert!(matches!(b.d.create_target(&desc), Err(Error::Stale(_))));
    b.d.destroy_target(target).unwrap();
    let recording = b.d.record().unwrap();
    let c = recording.commands().unwrap();
    let wrong = c.raster(&pass(target, &BLACK)).end().finish();
    assert!(recording.submit([wrong]).is_err());
    let next = Submission(b.d.done().unwrap().0 + 1);
    assert_eq!(play!(b, |c| c), next, "a refused submission never happened");

    let mut other = (b.bench.open)().unwrap();
    let foreign = TextureDesc::flat("foreign", COLOR, SIZE, TextureUse::COLOR);
    let foreign = other.create_texture(&foreign).unwrap();
    assert!(matches!(b.d.destroy_texture(foreign), Err(Error::Stale(_))));
    (b.bench.quiet)(&other).unwrap()
}

fn retired<D: Device>(b: &mut Bed<D>) {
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
    let mut read = vec![];
    for round in 0..12 {
        let tint = [round as f32 / 15., 0., 0., 1.];
        let tints = b.buffer(
            BufferUse::STORAGE,
            Access::STORAGE_VERTEX,
            &floats(&[tint; 4].concat()),
        );
        let range = BufferRange {
            buffer: tints,
            offset: 0,
            size: 64,
        };
        let group = b.group(layout, &[(0, Resource::Storage(range))]);
        let picture = b.picture();
        let target = b.target(picture, None);
        let recording = b.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        let mut p = c.raster(&pass(target, &BLACK));
        p.pipeline(pipeline);
        p.group(2, group);
        p.draw(0..6, 0..4);
        c = p.end();
        c.barriers(&[change(picture, Access::COLOR, GREATEST)]);
        let mut c = c.copies("read", None);
        read.push(c.read_texture(TexturePart::whole(picture), SIZE).unwrap());
        let done = c.end().finish();
        recording.submit([done]).unwrap();
        b.d.destroy_buffer(tints).unwrap();
        b.d.destroy_group(group).unwrap();
        b.d.destroy_target(target).unwrap();
        b.d.destroy_texture(picture).unwrap()
    }
    b.d.wait_idle().unwrap();
    for (round, r) in read.into_iter().enumerate() {
        assert_eq!(pixel(&b.read(r), 9, 9), [round as u8 * 17, 0, 0, 255])
    }
}

fn surface<D: Device>(b: &mut Bed<D>) {
    let format = COLOR;
    let surface = (b.bench.surface)(&mut b.d, format, SIZE).unwrap();
    let first = b.d.surface(surface).unwrap();
    assert_eq!((first.format, first.size), (format, SIZE));
    b.d.resize_surface(surface, SIZE).unwrap();
    assert_eq!(b.d.surface(surface).unwrap(), first);
    let make = |b: &mut Bed<D>| {
        b.d.create_target(&TargetDesc {
            name: "surface",
            colors: &[ColorView::Surface(surface)],
            resolves: &[],
            depth: None,
            inputs: &[],
        })
        .unwrap()
    };
    let old = make(b);
    let mut target = old;
    for round in 0..8 {
        if round == 5 {
            b.d.resize_surface(surface, [32, 48]).unwrap();
            let now = b.d.surface(surface).unwrap();
            assert_eq!((now.size, now.upright()), ([32, 48], [32, 48]));
            assert_ne!(now.chain, first.chain);
            target = make(b)
        }
        let recording = b.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        assert_eq!(c.acquire(surface).unwrap(), Acquired::Ready);
        assert!(c.acquire(surface).is_err(), "acquired twice");
        let ops = [cleared([round as f32 / 15., 1., 0., 1.])];
        let done = c.raster(&pass(target, &ops)).end().finish();
        recording.submit([done]).unwrap();
        if round % 3 == 1 || round > 5 {
            let shown = (b.bench.shown)(&mut b.d, surface).unwrap();
            let size = b.d.surface(surface).unwrap().size;
            assert_eq!(shown.len() as u64, format.bytes(size));
            assert_eq!(shown[..4], [round as u8 * 17, 255, 0, 255])
        }
    }
    let recording = b.d.record().unwrap();
    let mut c = recording.commands().unwrap();
    c.acquire(surface).unwrap();
    let wrong = c.raster(&pass(old, &BLACK)).end().finish();
    let done = recording.submit([wrong]);
    assert!(done.is_err(), "a target outlives the images of its surface");
    b.d.destroy_target(old).unwrap();
    b.d.destroy_surface(surface).unwrap();
    assert!(b.d.surface(surface).is_err(), "a surface outlives itself")
}

fn timers<D: Device>(b: &mut Bed<D>) {
    let picture = b.picture();
    let target = b.target(picture, None);
    let look = Look::new(
        "half_vertex",
        "white_fragment",
        b.bare(),
        outputs(&[COLOR], None),
    );
    let pipeline = b.pipeline(&look);
    let submission = play!(b, |c| {
        c.barriers(&[change(picture, Access::NONE, Access::COLOR)]);
        for timer in [3, 5, 3] {
            let mut p = c.raster(&PassDesc {
                timer: Some(timer),
                ..pass(target, &BLACK)
            });
            if timer == 3 {
                p.pipeline(pipeline);
                p.draw(0..3, 0..4000)
            }
            c = p.end();
            c.barriers(&[change(picture, Access::COLOR, Access::COLOR)])
        }
        c
    });
    let mut seen = None;
    while let Some(t) = b.d.timings().unwrap() {
        if t.submission == submission {
            seen = Some(t)
        }
    }
    if !b.d.support().caps.timing {
        return assert_eq!(seen, None);
    }
    let t = seen.unwrap();
    let numbers: Vec<u16> = t.spans.iter().map(|s| s.0).collect();
    assert_eq!(numbers, [3, 5]);
    let [long, short] = [0, 1].map(|i| t.spans[i].1);
    assert!(long > short && short >= 0., "{t:?}");
    assert!(long + short <= t.total * 1.01 && t.total < 1000., "{t:?}")
}

fn sealed<D: Device>(b: &mut Bed<D>) {
    let signature = b.bare();
    let look = Look::new(
        "half_vertex",
        "white_fragment",
        signature,
        outputs(&[COLOR], None),
    );
    b.pipeline(&look);
    let before = b.d.created();
    assert_eq!((before.pipelines, before.late_pipelines), (1, 0));
    b.d.seal();
    let late = b.try_pipeline(&look);
    if cfg!(debug_assertions) {
        assert!(matches!(late, Err(Error::Sealed(_))))
    } else {
        assert!(late.is_ok() && b.d.created().late_pipelines == 1)
    }
}
