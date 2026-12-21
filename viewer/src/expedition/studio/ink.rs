//! Glyphs come from the machine running the editor. The game viewport has
//! its own texture and never passes through a screenshot or a CPU copy.
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, path::PathBuf};

pub const SIDE: u32 = 1024;
const EM: f32 = 28.;
pub type Pt = [f32; 2];
#[derive(Clone, Copy, Debug)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);
impl Rect {
    pub fn inside(self, p: Pt) -> bool {
        p[0] >= self.0 && p[0] < self.0 + self.2 && p[1] >= self.1 && p[1] < self.1 + self.3
    }
    pub fn inset(self, v: f32) -> Self {
        Self(self.0 + v, self.1 + v, self.2 - v * 2., self.3 - v * 2.)
    }
    pub fn mid(self) -> Pt {
        [self.0 + self.2 * 0.5, self.1 + self.3 * 0.5]
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd)]
pub enum Face {
    Text,
    Bold,
    Mono,
}
pub use Face::{Bold, Mono, Text};
struct Letter {
    advance: f32,
    area: Rect,
    uv: Rect,
}
pub struct Fonts {
    pub atlas: Vec<u8>,
    letters: BTreeMap<(Face, char), Letter>,
}
fn local(face: Face) -> Result<FontArc> {
    #[cfg(windows)]
    let paths = {
        let root = PathBuf::from(std::env::var_os("SystemRoot").context("Missing Windows root")?)
            .join("Fonts");
        let family = match face {
            Text => "segoeui.ttf",
            Bold => "seguisb.ttf",
            Mono => "consola.ttf",
        };
        [root.join(family), root.join("arial.ttf")]
    };
    #[cfg(not(windows))]
    let paths = {
        let root = PathBuf::from("/usr/share/fonts/truetype");
        let (a, b) = match face {
            Text => ("DejaVuSans.ttf", "LiberationSans-Regular.ttf"),
            Bold => ("DejaVuSans-Bold.ttf", "LiberationSans-Bold.ttf"),
            Mono => ("DejaVuSansMono.ttf", "LiberationMono-Regular.ttf"),
        };
        [
            root.join("dejavu").join(a),
            root.join("liberation2").join(b),
        ]
    };
    paths
        .iter()
        .find_map(|p| {
            let len = std::fs::metadata(p).ok()?.len();
            if len > 16 * 1024 * 1024 {
                return None;
            }
            FontArc::try_from_vec(std::fs::read(p).ok()?).ok()
        })
        .context(
            "Studio requires local Segoe UI or Arial on Windows, DejaVu or Liberation 2 on Linux",
        )
}
impl Fonts {
    pub fn load() -> Result<Self> {
        let mut atlas = vec![0; (SIDE * SIDE) as usize];
        atlas[0] = 255;
        let mut letters = BTreeMap::new();
        let (mut x, mut y, mut row) = (3u32, 3u32, 0u32);
        for face in [Text, Bold, Mono] {
            let font = local(face)?;
            let px =
                EM * font.height_unscaled() / font.units_per_em().context("Missing font scale")?;
            let scaled = font.as_scaled(PxScale::from(px));
            for code in 32..127u8 {
                let c = code as char;
                let id = scaled.glyph_id(c);
                let advance = scaled.h_advance(id);
                let mut letter = Letter {
                    advance,
                    area: Rect(0., 0., 0., 0.),
                    uv: Rect(0., 0., 0., 0.),
                };
                if let Some(glyph) =
                    font.outline_glyph(id.with_scale_and_position(px, point(0., 0.)))
                {
                    let bounds = glyph.px_bounds();
                    let (w, h) = (bounds.width() as u32, bounds.height() as u32);
                    ensure!(w <= 128 && h <= 128, "Unexpected local glyph size");
                    if x + w + 2 >= SIDE {
                        x = 3;
                        y += row + 3;
                        row = 0;
                    }
                    ensure!(y + h + 2 < SIDE, "Font atlas full");
                    glyph.draw(|dx, dy, a| {
                        atlas[((y + dy) * SIDE + x + dx) as usize] = (255. * a).round() as u8;
                    });
                    letter.area = Rect(bounds.min.x, bounds.min.y, w as f32, h as f32);
                    let n = 1. / SIDE as f32;
                    letter.uv = Rect(x as f32 * n, y as f32 * n, w as f32 * n, h as f32 * n);
                    x += w + 3;
                    row = row.max(h);
                }
                letters.insert((face, c), letter);
            }
        }
        Ok(Self { atlas, letters })
    }
    fn at(&self, face: Face, c: char) -> &Letter {
        self.letters
            .get(&(face, c))
            .unwrap_or_else(|| &self.letters[&(face, '?')])
    }
    pub fn width(&self, s: &str, face: Face, size: f32) -> f32 {
        s.chars().map(|c| self.at(face, c).advance).sum::<f32>() * (size / EM)
    }
}
pub struct Ink<'a> {
    pub data: Vec<u8>,
    pub fonts: &'a Fonts,
    w: f32,
    h: f32,
}
fn rgba(c: u32, a: f32) -> [f32; 4] {
    fn channel(v: u32) -> f32 {
        let x = (v & 255) as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    }
    [channel(c >> 16), channel(c >> 8), channel(c), a]
}
impl<'a> Ink<'a> {
    pub fn new(fonts: &'a Fonts, w: f32, h: f32) -> Self {
        Self {
            fonts,
            w,
            h,
            data: Vec::with_capacity(768 * 1024),
        }
    }
    fn vertex(&mut self, [x, y]: Pt, [u, v]: Pt, [r, g, b, a]: [f32; 4]) {
        let values =
            [x * 2. / self.w - 1., 1. - 2. * y / self.h, u, v, r, g, b, a].map(f32::to_ne_bytes);
        self.data.extend_from_slice(values.as_flattened());
    }
    fn tile(&mut self, Rect(x, y, w, h): Rect, Rect(u, v, du, dv): Rect, tint: [f32; 4]) {
        for [a, b] in [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]] {
            self.vertex([x + a * w, y + b * h], [u + du * a, v + dv * b], tint);
        }
    }
    pub fn image(&mut self, r: Rect) {
        self.tile(r, Rect(-1., 0., -1., 1.), [1.; 4]);
    }
    pub fn rect(&mut self, r: Rect, c: u32) {
        self.fade(r, c, 1.);
    }
    pub fn fade(&mut self, r: Rect, c: u32, a: f32) {
        self.tile(r, Rect(0., 0., 0., 0.), rgba(c, a));
    }
    pub fn tri(&mut self, points: [Pt; 3], c: u32) {
        let col = rgba(c, 1.);
        for p in points {
            self.vertex(p, [0., 0.], col);
        }
    }
    pub fn line(&mut self, p: Pt, q: Pt, w: f32, c: u32) {
        let (x, y) = (q[0] - p[0], q[1] - p[1]);
        let length = x.hypot(y).max(1e-5);
        let d = [-y / length, x / length];
        let edge = |p: Pt, s: f32| [p[0] + d[0] * s, p[1] + d[1] * s];
        let col = rgba(c, 1.);
        let clear = rgba(c, 0.);
        let r = (w - 0.74).max(0.08) * 0.5;
        for (a, b, v, f) in [
            (-r - 0.89, -r, clear, col),
            (-r, r, col, col),
            (r, r + 0.89, col, clear),
        ] {
            for (point, dist, tint) in [
                (p, a, v),
                (p, b, f),
                (q, b, f),
                (q, b, f),
                (q, a, v),
                (p, a, v),
            ] {
                self.vertex(edge(point, dist), [0., 0.], tint);
            }
        }
    }
    pub fn circle(&mut self, p: Pt, r: f32, c: u32) {
        self.round(Rect(p[0] - r, p[1] - r, 2. * r, 2. * r), r, c);
    }
    pub fn round(&mut self, r: Rect, radius: f32, c: u32) {
        self.soft(r, radius, c, 1.);
    }
    pub fn soft(&mut self, rect: Rect, radius: f32, c: u32, alpha: f32) {
        let Rect(x, y, w, h) = rect;
        let r = radius.min(0.5 * w).min(0.5 * h);
        if r < 0.6 {
            self.fade(rect, c, alpha);
            return;
        }
        let col = rgba(c, alpha);
        let clear = rgba(c, 0.);
        let mut start = None;
        let mut prev = None;
        for (i, [a, b]) in [
            [x + w - r, y + h - r],
            [x + r, y + h - r],
            [x + r, y + r],
            [x + w - r, y + r],
        ]
        .into_iter()
        .enumerate()
        {
            for j in 0..=5 {
                let t = std::f32::consts::FRAC_PI_2 * (i as f32 + j as f32 / 5.);
                let point = |radius: f32| [a + radius * t.cos(), b + radius * t.sin()];
                let v = (point(r - 0.41), point(r + 0.42));
                if let Some(last) = prev {
                    self.edge(rect.mid(), last, v, col, clear);
                }
                prev = Some(v);
                start.get_or_insert(v);
            }
        }
        self.edge(rect.mid(), prev.unwrap(), start.unwrap(), col, clear);
    }
    fn edge(&mut self, centre: Pt, (a, b): (Pt, Pt), (p, q): (Pt, Pt), v: [f32; 4], f: [f32; 4]) {
        for (point, tint) in [
            (centre, v),
            (a, v),
            (p, v),
            (a, v),
            (b, f),
            (p, v),
            (p, v),
            (b, f),
            (q, f),
        ] {
            self.vertex(point, [0., 0.], tint);
        }
    }
    pub fn text(&mut self, p: Pt, s: &str, font: Face, size: f32, c: u32) {
        self.fit(p, s, font, size, c, f32::MAX);
    }
    pub fn fit(&mut self, [mut x, y]: Pt, s: &str, font: Face, size: f32, c: u32, width: f32) {
        let end = x + width;
        let k = size / EM;
        let col = rgba(c, 1.);
        for ch in s.chars() {
            let g = self.fonts.at(font, ch);
            if x + g.advance * k > end {
                break;
            }
            let Rect(b, t, w, h) = g.area;
            if w > 0. {
                self.tile(
                    Rect(x + b * k, y + size * 0.354 + t * k, w * k, h * k),
                    g.uv,
                    col,
                );
            }
            x += g.advance * k;
        }
    }
    pub fn centre(&mut self, [x, y]: Pt, s: &str, font: Face, size: f32, c: u32) {
        self.text(
            [x - self.fonts.width(s, font, size) * 0.5, y],
            s,
            font,
            size,
            c,
        );
    }
    pub fn right(&mut self, [x, y]: Pt, s: &str, font: Face, size: f32, c: u32) {
        self.text([x - self.fonts.width(s, font, size), y], s, font, size, c);
    }
}
