use super::*;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

const WINDOW: [u32; 2] = [320, 240];
const LARGE: [u32; 2] = [420, 300];
const FORMATS: [Format; 2] = [Format::Bgra8Unorm, Format::Rgba8Unorm];
const DESC: SurfaceDesc = SurfaceDesc {
    formats: &FORMATS,
    pace: Pace::Display,
};
// Presenting tells nobody when the picture stands on the display, and a PC
// without a GPU still shows the queued ones for seconds.
const ARRIVAL: Duration = Duration::from_secs(2);
const RED: [f32; 4] = [1., 0., 0.2, 1.];
const GREEN: [f32; 4] = [0., 0.8, 0.4, 1.];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Size([u32; 2]),
    Minimise,
    Restore,
}

type Create<'a, D> = dyn Fn(&mut D, &SurfaceDesc) -> Result<Surface> + 'a;
type Change<'a, D, To> = dyn Fn(&mut D, Surface) -> Result<To> + 'a;
type Seen<'a> = dyn Fn() -> ([u32; 2], Vec<u8>) + 'a;

pub struct Stage<'a, D: Device> {
    pub create: Box<Create<'a, D>>,
    pub away: Box<Change<'a, D, ()>>,
    pub back: Box<Change<'a, D, Surface>>,
    pub act: Box<dyn Fn(Act) -> bool + 'a>,
    pub seen: Box<Seen<'a>>,
    // Whether `acquire` has to notice a window of another size. Android never
    // says it to Vulkan.
    pub notices: bool,
}

pub fn cases<D: Device>() -> Vec<Case<D>> {
    vec![
        ("a window shows what was drawn", shows),
        ("formats and pace of a window", formats),
        ("a dropped recording keeps the image", dropped),
        ("a resize to the same size", same),
        ("a window of another size", grown),
        ("hidden and back", hidden),
        ("a window taken away and given back", taken),
        ("a destroyed surface frees its window", destroyed),
        ("200 resizes with frames in flight", resizes),
    ]
}

struct Show {
    surface: Surface,
    target: Option<(Target, SurfaceInfo)>,
}

impl<D: Device> Bed<'_, D> {
    fn stage(&self) -> &Stage<'_, D> {
        self.bench.window.as_ref().expect("a window")
    }
    fn show(&mut self) -> Show {
        let stage = self.bench.window.as_ref().expect("a window");
        (stage.act)(Act::Restore);
        (stage.act)(Act::Size(WINDOW));
        let surface = (stage.create)(&mut self.d, &DESC).unwrap();
        assert_eq!(self.d.surface(surface).unwrap().upright(), WINDOW);
        Show {
            surface,
            target: None,
        }
    }
    fn target_of(&mut self, show: &mut Show) -> Target {
        let info = self.d.surface(show.surface).unwrap();
        if let Some((target, of)) = show.target {
            if of == info {
                return target;
            }
            self.d.destroy_target(target).unwrap()
        }
        let desc = TargetDesc {
            name: "window",
            colors: &[ColorView::Surface(show.surface)],
            ..Default::default()
        };
        let target = self.d.create_target(&desc).unwrap();
        show.target = Some((target, info));
        target
    }
    fn try_frame(&mut self, show: &mut Show, color: [f32; 4]) -> Acquired {
        let target = self.target_of(show);
        let recording = self.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        let answer = c.acquire(show.surface).unwrap();
        if answer == Acquired::Ready {
            c = c.raster(&pass(target, &[cleared(color)])).end()
        }
        let done = c.finish();
        recording.submit([done]).unwrap();
        answer
    }
    fn frame(&mut self, show: &mut Show, color: [f32; 4]) -> Acquired {
        for _ in 0..40 {
            match self.try_frame(show, color) {
                Acquired::Skip => sleep(Duration::from_millis(5)),
                other => return other,
            }
        }
        Acquired::Skip
    }
    fn ready(&mut self, show: &mut Show, color: [f32; 4]) {
        assert_eq!(self.frame(show, color), Acquired::Ready)
    }
    fn check(&mut self, size: [u32; 2], color: [f32; 4]) {
        self.check_each(size, |_, _| color)
    }
    fn check_each(&mut self, size: [u32; 2], color: impl Fn(u32, u32) -> [f32; 4]) {
        self.d.wait_idle().unwrap();
        let (mut since, mut last) = (Instant::now(), None);
        while let Some(wrong) = self.wrong(size, &color) {
            if last.as_ref() != Some(&wrong) {
                (since, last) = (Instant::now(), Some(wrong.clone()))
            }
            assert!(since.elapsed() < ARRIVAL, "{wrong} for {ARRIVAL:?}");
            sleep(Duration::from_millis(5))
        }
    }
    fn wrong(&self, size: [u32; 2], color: impl Fn(u32, u32) -> [f32; 4]) -> Option<String> {
        let (of, bytes) = (self.stage().seen)();
        assert_eq!(of, size);
        // Windows 11 cuts the corners of a window.
        let edge = |v: u32, of: u32| v < 12 || v + 12 >= of;
        let inner = |x, y| !(edge(x, size[0]) && edge(y, size[1]));
        let all = (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (x, y)));
        all.filter(|&(x, y)| inner(x, y)).find_map(|(x, y)| {
            let [r, g, b, _] = color(x, y).map(|v| (v * 255.).round() as u8);
            let at = (y * size[0] + x) as usize * 4;
            let seen = &bytes[at..at + 3];
            let far = seen.iter().zip([b, g, r]).any(|(a, b)| a.abs_diff(b) > 1);
            far.then(|| format!("{seen:?} at {x}, {y} instead of {:?}", [b, g, r]))
        })
    }
}

fn shows<D: Device>(b: &mut Bed<D>) {
    let mut show = b.show();
    let stages = Stages::GRAPHICS;
    let signature = b.signature([None; GROUPS], DrawData::Inline { bytes: 32, stages });
    let format = b.d.surface(show.surface).unwrap().format;
    let look = Look::new(
        "small_vertex",
        "small_fragment",
        signature,
        outputs(&[format], None),
    );
    let pipeline = b.pipeline(&look);
    let area = [-1., 0.75, 0., 1.];
    for _ in 0..4 {
        let target = b.target_of(&mut show);
        let recording = b.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        assert_eq!(c.acquire(show.surface).unwrap(), Acquired::Ready);
        assert!(c.acquire(show.surface).is_err(), "acquired twice");
        let mut p = c.raster(&pass(target, &[cleared(RED)]));
        p.pipeline(pipeline);
        p.data(&floats(&[area, GREEN].concat()));
        p.draw(0..6, 0..1);
        let done = p.end().finish();
        recording.submit([done]).unwrap();
    }
    let [w, h] = WINDOW;
    b.check_each(WINDOW, |x, y| {
        let inside = x < w / 2 && y < h / 8;
        if inside { GREEN } else { RED }
    })
}

fn formats<D: Device>(b: &mut Bed<D>) {
    let none = SurfaceDesc {
        formats: &[Format::R8Unorm],
        ..DESC
    };
    let refused = (b.bench.window.as_ref().unwrap().create)(&mut b.d, &none);
    assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");
    for pace in [Pace::Display, Pace::Free] {
        let desc = SurfaceDesc {
            formats: &[Format::R8Unorm, Format::Bgra8Srgb, Format::Rgba8Srgb],
            pace,
        };
        let stage = b.bench.window.as_ref().unwrap();
        (stage.act)(Act::Restore);
        (stage.act)(Act::Size(WINDOW));
        let surface = match (stage.create)(&mut b.d, &desc) {
            Err(Error::Unsupported(why)) if pace == Pace::Free => {
                println!("  not free: {why}");
                continue;
            }
            made => made.unwrap(),
        };
        let format = b.d.surface(surface).unwrap().format;
        assert!(desc.formats[1..].contains(&format), "{format:?}");
        let mut show = Show {
            surface,
            target: None,
        };
        for _ in 0..6 {
            b.ready(&mut show, [0.5, 0., 1., 1.])
        }
        b.check(WINDOW, [188. / 255., 0., 1., 1.]);
        b.d.destroy_surface(surface).unwrap()
    }
}

fn dropped<D: Device>(b: &mut Bed<D>) {
    let mut show = b.show();
    b.ready(&mut show, RED);
    let drop_one = |b: &mut Bed<D>, show: &mut Show| {
        let target = b.target_of(show);
        let recording = b.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        assert_eq!(c.acquire(show.surface).unwrap(), Acquired::Ready);
        let _ = c.raster(&pass(target, &[cleared(GREEN)])).end().finish();
    };
    for _ in 0..12 {
        drop_one(b, &mut show)
    }
    b.check(WINDOW, RED);
    b.ready(&mut show, GREEN);
    b.check(WINDOW, GREEN);

    drop_one(b, &mut show);
    (b.stage().act)(Act::Size(LARGE));
    b.d.resize_surface(show.surface, LARGE).unwrap();
    b.ready(&mut show, RED);
    b.check(LARGE, RED);
    drop_one(b, &mut show);
    b.d.destroy_surface(show.surface).unwrap()
}

fn same<D: Device>(b: &mut Bed<D>) {
    let mut show = b.show();
    b.ready(&mut show, RED);
    let before = b.d.surface(show.surface).unwrap();
    let (target, _) = show.target.unwrap();
    for _ in 0..5 {
        b.d.resize_surface(show.surface, WINDOW).unwrap();
        assert_eq!(b.d.surface(show.surface).unwrap(), before);
        b.ready(&mut show, GREEN)
    }
    assert_eq!(show.target.unwrap().0, target);
    b.check(WINDOW, GREEN)
}

fn grown<D: Device>(b: &mut Bed<D>) {
    let mut show = b.show();
    b.ready(&mut show, RED);
    let before = b.d.surface(show.surface).unwrap();
    (b.stage().act)(Act::Size(LARGE));
    let told = (0..20).any(|_| b.frame(&mut show, RED) == Acquired::Resize);
    if told || b.stage().notices {
        assert!(told, "nobody said that the window has another size");
        assert_eq!(b.try_frame(&mut show, RED), Acquired::Resize, "only once")
    }
    b.d.resize_surface(show.surface, LARGE).unwrap();
    let after = b.d.surface(show.surface).unwrap();
    assert_eq!((after.size, after.upright()), (LARGE, LARGE));
    assert_ne!(after.chain, before.chain);
    b.ready(&mut show, GREEN);
    b.check(LARGE, GREEN)
}

fn hidden<D: Device>(b: &mut Bed<D>) {
    let mut show = b.show();
    b.ready(&mut show, RED);
    let before = b.d.surface(show.surface).unwrap();
    b.d.resize_surface(show.surface, [0; 2]).unwrap();
    for _ in 0..5 {
        assert_eq!(b.try_frame(&mut show, GREEN), Acquired::Skip)
    }
    assert_eq!(b.d.surface(show.surface).unwrap(), before);
    b.check(WINDOW, RED);
    b.d.resize_surface(show.surface, WINDOW).unwrap();
    assert_eq!(b.d.surface(show.surface).unwrap(), before);
    b.ready(&mut show, GREEN);
    b.check(WINDOW, GREEN);

    if !(b.stage().act)(Act::Minimise) {
        return println!("  this window is never minimised");
    }
    let last = (0..20).map(|_| b.try_frame(&mut show, RED)).last();
    assert_eq!(last, Some(Acquired::Skip));
    b.d.resize_surface(show.surface, WINDOW).unwrap();
    assert_eq!(b.try_frame(&mut show, RED), Acquired::Skip);
    (b.stage().act)(Act::Restore);
    if b.frame(&mut show, RED) == Acquired::Resize {
        b.d.resize_surface(show.surface, WINDOW).unwrap();
        b.ready(&mut show, RED)
    }
    b.check(WINDOW, RED)
}

fn taken<D: Device>(b: &mut Bed<D>) {
    let mut show = b.show();
    for _ in 0..3 {
        b.ready(&mut show, RED)
    }
    for round in 0..3 {
        let stage = b.bench.window.as_ref().unwrap();
        (stage.away)(&mut b.d, show.surface).unwrap();
        if b.d.surface(show.surface).is_ok() {
            assert_eq!(b.try_frame(&mut show, GREEN), Acquired::Skip);
            b.d.resize_surface(show.surface, WINDOW).unwrap();
            assert_eq!(b.try_frame(&mut show, GREEN), Acquired::Skip)
        }
        let back = (stage.back)(&mut b.d, show.surface).unwrap();
        if back == show.surface {
            assert_eq!(b.try_frame(&mut show, GREEN), Acquired::Resize);
            b.d.resize_surface(show.surface, WINDOW).unwrap()
        } else if let Some((old, _)) = show.target.take() {
            b.d.destroy_target(old).unwrap()
        }
        show.surface = back;
        let color = [round as f32 / 5., 1., 0., 1.];
        b.ready(&mut show, color);
        b.check(WINDOW, color)
    }
}

fn destroyed<D: Device>(b: &mut Bed<D>) {
    for round in 0..4 {
        let mut show = b.show();
        let color = [0., round as f32 / 5., 1., 1.];
        for _ in 0..3 {
            b.ready(&mut show, color)
        }
        if round == 3 {
            b.check(WINDOW, color)
        }
        b.d.destroy_surface(show.surface).unwrap();
        assert!(matches!(b.d.surface(show.surface), Err(Error::Stale(_))));
        let recording = b.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        assert!(c.acquire(show.surface).is_err(), "acquired after its end")
    }
}

fn resizes<D: Device>(b: &mut Bed<D>) {
    let mut show = b.show();
    let stages = Stages::GRAPHICS;
    let signature = b.signature([None; GROUPS], DrawData::Inline { bytes: 32, stages });
    let format = b.d.surface(show.surface).unwrap().format;
    let look = Look::new(
        "small_vertex",
        "small_fragment",
        signature,
        outputs(&[format], None),
    );
    let pipeline = b.pipeline(&look);
    let (mut size, mut layers, mut met) = (WINDOW, 1, 0);
    let mut last = None;
    for i in 0..200u32 {
        size = [200 + i * 37 % 240, 120 + i * 53 % 200];
        (b.stage().act)(Act::Size(size));
        // Moving a window takes longer than a small frame, so the frames grow
        // until one is still being drawn afterwards.
        if last.is_some_and(|last| b.d.done().unwrap() < last) {
            met += 1
        } else {
            layers = (layers * 2).min(1 << 16)
        }
        b.d.resize_surface(show.surface, size).unwrap();
        assert_eq!(b.d.surface(show.surface).unwrap().size, size);
        for _ in 0..1 + u32::from(i % 3 == 0) {
            let target = b.target_of(&mut show);
            let recording = b.d.record().unwrap();
            let mut c = recording.commands().unwrap();
            assert_eq!(c.acquire(show.surface).unwrap(), Acquired::Ready);
            let mut p = c.raster(&pass(target, &[cleared(RED)]));
            p.pipeline(pipeline);
            p.data(&floats(&[-1., -1., 1., 1., i as f32 / 255., 0., 1., 1.]));
            p.draw(0..6, 0..layers);
            let done = p.end().finish();
            last = Some(recording.submit([done]).unwrap())
        }
    }
    println!("  {met} resizes met a frame in flight, {layers} layers");
    assert!(met > 100, "only {met} resizes met a frame in flight");
    b.check(size, [199. / 255., 0., 1., 1.])
}
