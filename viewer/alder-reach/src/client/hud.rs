use crate::math::*;

const INK: u32 = 0x08171e;
const TEXT: u32 = 0xfff5df;

pub(crate) mod strokes;
use strokes::{grid, outline};

#[derive(Default)]
pub struct Hud(pub Vec<u8>);

impl Hud {
    fn tri(&mut self, pts: [[f32; 2]; 3], colour: u32, opacity: f32) {
        let V(r, g, b) = V::rgb(colour);
        for [x, y] in pts {
            for v in [x / 640. - 1., 1. - y / 360., r, g, b, opacity] {
                self.0.extend(v.to_ne_bytes())
            }
        }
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
        let V(r, g, b) = V::rgb(INK);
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
                for value in [u / 640. - 1., 1. - v / 360., r, g, b, o] {
                    self.0.extend(value.to_ne_bytes());
                }
            }
        }
    }
    pub fn sigil(&mut self, x: f32, y: f32, r: f32, accent: u32) {
        self.diamond(x, y, r + 1.27, INK);
        self.diamond(x, y, r, accent);
        self.diamond(x, y, r - 1.64, INK);
        self.diamond(x, y, r * 0.39, accent);
    }
    pub fn prompt(&mut self, right: f32, y: f32, items: &[(&str, &str)]) {
        let mut x = right;
        for (key, word) in items.iter().rev() {
            let title = word.len() as f32 * 10.45;
            let cap = key.len() as f32 * 9.48 + 14.;
            x -= title + cap + 10.;
            self.rect(x, y, cap, 22., 0xfff7dc, 0.92);
            self.text(x + 7., y + 6., 1.58, key, INK);
            self.text(x + cap + 10., y + 5., 1.74, word, TEXT);
            x -= 20.;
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
