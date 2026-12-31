use crate::{
    math::*,
    menu::Menu,
    phrase::{Phrase, stroke_line},
};
use std::{borrow::Cow, slice};

const INK: u32 = 0x08171e;
const TEXT: u32 = 0xfff5df;

pub(crate) mod strokes;
use strokes::{grid, outline};

#[derive(Default)]
pub struct Hud(pub Vec<u8>);

impl Hud {
    fn corner(&mut self, [x, y]: [f32; 2], colour: u32, opacity: f32) {
        let [r, g, b] = V::rgb(colour).array().map(|v| v * v);
        for v in [x, y, r, g, b, opacity] {
            self.0.extend(v.to_le_bytes())
        }
    }
    fn tri(&mut self, pts: [[f32; 2]; 3], colour: u32, opacity: f32) {
        pts.iter().for_each(|&at| self.corner(at, colour, opacity))
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: u32, a: f32) {
        self.tri([[x, y], [x + w, y], [x, y + h]], c, a);
        self.tri([[x + w, y], [x + w, y + h], [x, y + h]], c, a);
    }

    pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, accent: u32) {
        self.rect(x, y, w, h, INK, 0.91);
        self.rect(x, y, w, 1., accent, 0.65);
        self.rect(x, y + h - 1., w, 1., accent, 0.31);
        self.rect(x - 2., y + 0.5 * h - 5., 3., 10., accent, 1.);
    }
    pub fn diamond(&mut self, x: f32, y: f32, r: f32, c: u32) {
        self.tri([[x - r, y], [x, y - r * 1.32], [x + r, y]], c, 1.);
        self.tri([[x - r, y], [x, y + r * 1.32], [x + r, y]], c, 0.76);
    }
    pub fn stroke(&mut self, a: [f32; 2], b: [f32; 2], width: f32, c: u32) {
        let [x, y] = a;
        let [u, v] = b;
        let dx = u - x;
        let dy = v - y;
        let r = width * 0.5 / (dx * dx + dy * dy).sqrt().max(0.0001);
        let (sx, sy) = (dx * r, dy * r);
        let [x, y] = [x - sx * 0.59, y - sy * 0.59];
        let [u, v] = [u + sx * 0.59, v + sy * 0.59];
        let (l, m, n, p) = (
            [x - sy, y + sx],
            [x + sy, y - sx],
            [u + sy, v - sx],
            [u - sy, v + sx],
        );
        self.tri([l, m, n], c, 1.);
        self.tri([n, p, l], c, 1.);
    }
    pub fn text(&mut self, x: f32, y: f32, s: f32, message: &str, c: u32) {
        let u = s * 0.524;
        for (k, ch) in message.chars().enumerate() {
            let x = x + (k as f32 * 6. + 0.55) * s;
            let ch = ch.to_ascii_uppercase();
            for path in outline(ch).split_whitespace() {
                let mut last = None;
                for pair in path.as_bytes().as_chunks::<2>().0 {
                    let pos = [x + grid(pair[0]) * u, y + grid(pair[1]) * u];
                    if let Some(prev) = last {
                        self.stroke(prev, pos, s * 0.773, c);
                    }
                    last = Some(pos);
                }
            }
        }
    }
    pub fn veil(&mut self, rect: [f32; 4], left: f32, right: f32) {
        let [x, y, w, h] = rect;
        let feather = (h * 0.19).min(12.);
        let stops = [
            (y - feather, 0.),
            (y, 1.),
            (y + h, 1.),
            (y + h + feather, 0.),
        ];
        for edge in stops.windows(2) {
            let [(a, oa), (z, oz)] = [edge[0], edge[1]];
            for (u, v, o) in [
                (x, a, left * oa),
                (x + w, a, right * oa),
                (x, z, left * oz),
                (x + w, a, right * oa),
                (x + w, z, right * oz),
                (x, z, left * oz),
            ] {
                self.corner([u, v], INK, o)
            }
        }
    }
    pub fn sigil(&mut self, x: f32, y: f32, r: f32, accent: u32) {
        self.diamond(x, y, r + 1.27, INK);
        self.diamond(x, y, r, accent);
        self.diamond(x, y, r - 1.64, INK);
        self.diamond(x, y, r * 0.39, accent);
    }
}

struct Cap<'a>(&'a str);

impl Phrase for Cap<'_> {
    fn text(&self, _: &str) -> Cow<'_, str> {
        self.0.into()
    }
    fn literal(&self) -> Option<&str> {
        Some(self.0)
    }
}

#[derive(Clone, Copy)]
pub struct Words<'a> {
    menu: &'a Menu,
    scale: [f32; 2],
}

impl<'a> Words<'a> {
    pub fn new(menu: &'a Menu, size: [u32; 2]) -> Self {
        let [w, h] = size.map(|v| v.max(1) as f32);
        Self {
            menu,
            scale: [w / 1280., h / 720.],
        }
    }

    pub fn key(self, token: &'a str) -> &'a str {
        self.menu.legend().key(token)
    }

    pub fn on_pad(self) -> bool {
        self.menu.legend().is_gamepad()
    }

    pub fn put(self, hud: &mut Hud, bounds: [f32; 4], word: impl Phrase, colour: u32) {
        self.row(hud, bounds, &[word], colour, false);
    }

    pub fn row(
        self,
        hud: &mut Hud,
        [x, y, w, h]: [f32; 4],
        row: &[impl Phrase],
        colour: u32,
        centered: bool,
    ) {
        let [dx, dy] = self.scale;
        let density = dx.min(dy);
        if let Some(ink) = self.menu.ink(row, w * dx / density, h * 1.35, density) {
            let left = x * dx / density
                + if centered {
                    (w * dx / density - ink.width()) * 0.5
                } else {
                    0.
                };
            ink.paint([left, (y + h * 0.5) * dy / density], |[x, y, w, h], a| {
                hud.rect(
                    x * density / dx,
                    y * density / dy,
                    w * density / dx,
                    h * density / dy,
                    colour,
                    a,
                )
            });
            return;
        }
        let label = stroke_line(row);
        let height = h.min(w / label.chars().count().max(1) as f32);
        let x = if centered {
            x + (w - label.chars().count() as f32 * height) * 0.5
        } else {
            x
        };
        hud.text(x, y + (h - height) * 0.5, height / 6., &label, colour);
    }

    pub fn prompts<P: Phrase>(self, hud: &mut Hud, left: f32, items: &[(&'a str, P)]) {
        let (right, gap) = (1247., 14.);
        let n = items.len().max(1) as f32;
        let step = (right - left + gap) / n;
        let width = step - gap;
        for (i, (token, name)) in items.iter().enumerate() {
            let x = left + step * i as f32;
            let key = self.key(token);
            let cap = (key.chars().count() as f32 * 8. + 17.).min(width * 0.52);
            hud.rect(x, 653., cap, 24., 0xfff7dc, 0.92);
            self.row(hud, [x + 5., 659., cap - 10., 12.], &[Cap(key)], INK, true);
            let rest = [x + cap + 7., 659., width - cap - 7., 12.];
            self.row(hud, rest, slice::from_ref(name), TEXT, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_stroke_font_draws_the_whole_pad_label() {
        let draw = |label| {
            let mut hud = Hud::default();
            hud.text(0., 0., 2., label, TEXT);
            hud.0
        };
        assert_eq!(draw("L2 + Circle"), draw("L2 + CIRCLE"));
        assert_ne!(draw("Cross"), draw("C"));
    }

    #[test]
    fn letters_and_numbers_are_complete() {
        for c in ('A'..='Z').chain('0'..='9') {
            assert!(!outline(c).is_empty());
            for stroke in outline(c).split_whitespace() {
                assert!(stroke.len().is_multiple_of(2));
                for pair in stroke.as_bytes().as_chunks::<2>().0 {
                    assert!(grid(pair[0]) <= 8. && grid(pair[1]) <= 12.);
                }
            }
        }
    }
}
