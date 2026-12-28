use super::{INK, Mesh, V, Y};
#[path = "../strokes.rs"]
pub(crate) mod strokes;
use strokes::{grid, outline};

pub(super) struct Panel {
    pub(super) mesh: Mesh,
    pub(super) scale: f32,
}

impl Panel {
    pub(super) fn face(&mut self, points: [[f32; 2]; 3], colour: u32, alpha: f32) {
        let c = V::rgb(colour);
        for [x, y] in points {
            self.mesh
                .vertex(V(x * self.scale, y * self.scale, 0.), Y, c, alpha);
        }
    }
    pub(super) fn quad(&mut self, [a, b, c, d]: [[f32; 2]; 4], colour: u32, alpha: f32) {
        self.face([a, b, c], colour, alpha);
        self.face([a, c, d], colour, alpha);
    }
    pub(super) fn rect(&mut self, [x, y, w, h]: [f32; 4], c: u32, a: f32) {
        self.quad([[x, y], [x + w, y], [x + w, y + h], [x, y + h]], c, a);
    }
    pub(super) fn plaque(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.rect([x + 7., y, w - 14., h], INK, 0.90);
        for (p, d) in [(x + 7., -7.), (x + w - 7., 7.)] {
            self.quad(
                [[p, y], [p + d, y + 7.], [p + d, y + h - 7.], [p, y + h]],
                INK,
                0.90,
            );
        }
    }
    pub(super) fn line(&mut self, [x, y]: [f32; 2], [u, v]: [f32; 2], width: f32, c: u32) {
        let (dx, dy) = (u - x, v - y);
        let t = width * 0.5 / dx.hypot(dy).max(0.0001);
        let (a, b) = (dx * t, dy * t);
        let (x, y, u, v) = (x - a * 0.64, y - b * 0.64, u + a * 0.64, v + b * 0.64);
        self.quad(
            [
                [x - b, y + a],
                [x + b, y - a],
                [u + b, v - a],
                [u - b, v + a],
            ],
            c,
            1.,
        );
    }
    pub(super) fn text(&mut self, x: f32, y: f32, h: f32, label: &str, c: u32) {
        let unit = h / 12.;
        for (i, ch) in label.chars().enumerate() {
            for path in outline(ch.to_ascii_uppercase()).split_ascii_whitespace() {
                let mut last = None;
                for pair in path.as_bytes().as_chunks::<2>().0 {
                    let point = [
                        x + (i as f32 * 11.7 + grid(pair[0])) * unit,
                        y + grid(pair[1]) * unit,
                    ];
                    if let Some(p) = last {
                        self.line(p, point, (h * 0.126).max(1.3), c);
                    }
                    last = Some(point)
                }
            }
        }
    }
}
