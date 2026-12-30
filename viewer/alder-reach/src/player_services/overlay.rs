//! The two players submit the same pixel-space triangles to the D3D12 stage.
//! Keep only the current panel. A resize or a visible edit rebuilds it.
use super::{Capture, Menu, Profile, Text};
use std::{cell::RefCell, rc::Rc};
use taktvale_windows::player::{
    Language,
    pad::{Button, Family},
};

use crate::hud::strokes;

#[derive(PartialEq)]
struct Stamp {
    size: [u32; 2],
    locale: Language,
    profile: Profile,
    row: usize,
    reading: Option<super::reader::Position>,
    options: bool,
    capture: Option<Capture>,
    status: Text,
    family: Family,
    pad: bool,
    silent: bool,
}

#[derive(Default)]
pub(super) struct Geometry(RefCell<Option<(Stamp, Rc<Vec<u8>>)>>);

impl Menu {
    pub(crate) fn overlay(&self, size: [u32; 2]) -> Rc<Vec<u8>> {
        let key = Stamp {
            size,
            locale: self.language(),
            profile: self.profile.clone(),
            row: self.row,
            reading: self.reader.position,
            options: self.options,
            capture: self.capture,
            status: self.message(),
            family: self.family(),
            pad: self.pad.last_pad,
            silent: self.sound.unavailable(),
        };
        let mut slot = self.geometry.0.borrow_mut();
        if slot.as_ref().is_none_or(|(k, _)| k != &key) {
            let mut canvas = Canvas {
                transform: Fit::new(size),
                vertices: slot
                    .take()
                    .and_then(|(_, v)| Rc::into_inner(v))
                    .unwrap_or_default(),
            };
            canvas.vertices.clear();
            self.draw(&mut canvas);
            *slot = Some((key, Rc::new(canvas.vertices)));
        }
        Rc::clone(&slot.as_ref().unwrap().1)
    }
}

struct Fit {
    scale: f32,
    offset: [f32; 2],
}

impl Fit {
    fn new([width, height]: [u32; 2]) -> Self {
        let scale = (width as f32 / 1280.)
            .min(height as f32 / 720.)
            .max(f32::EPSILON);
        Self {
            scale,
            offset: [
                (width as f32 - 1280. * scale) * 0.5,
                (height as f32 - 720. * scale) * 0.5,
            ],
        }
    }
}

pub(super) fn logical(size: [u32; 2], x: f64, y: f64) -> [f32; 2] {
    let Fit {
        scale,
        offset: [u, v],
    } = Fit::new(size);
    [(x as f32 - u) / scale, (y as f32 - v) / scale]
}

pub(super) struct Canvas {
    transform: Fit,
    vertices: Vec<u8>,
}

impl Canvas {
    pub fn density(&self) -> f32 {
        self.transform.scale
    }

    pub fn snap(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let Fit {
            scale,
            offset: [u, v],
        } = self.transform;
        [
            ((u + x * scale).round() - u) / scale,
            ((v + y * scale).round() - v) / scale,
        ]
    }

    // The stage takes linear RGB. Match the square-law conversion used by
    // the settlement HUD so both clients have the same menu contrast.
    fn quad(&mut self, points: [[f32; 2]; 4], colour: u32, alpha: f32) {
        let [_, r, g, b] = colour.to_be_bytes();
        let [r, g, b] = [r, g, b].map(|v| (f32::from(v) / 255.).powi(2));
        let Fit {
            scale,
            offset: [u, v],
        } = self.transform;
        for index in [0, 1, 2, 0, 2, 3] {
            let [x, y] = points[index];
            for f in [u + x * scale, v + y * scale, 0., 0., 0., 1., r, g, b, alpha] {
                self.vertices.extend_from_slice(&f.to_le_bytes());
            }
        }
    }

    pub fn fill(&mut self, [x, y, w, h]: [f32; 4], colour: u32, alpha: f32) {
        self.quad(
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            colour,
            alpha,
        );
    }

    fn stroke(&mut self, [u, v]: [f32; 2], [a, b]: [f32; 2], colour: u32, radius: f32) {
        let (dx, dy) = (a - u, b - v);
        let scale = radius / dx.hypot(dy).max(0.001);
        let [i, j] = [-dy * scale, dx * scale];
        self.quad(
            [
                [u - i, v - j],
                [a - i, b - j],
                [a + i, b + j],
                [u + i, v + j],
            ],
            colour,
            1.,
        );
    }

    // Installed typefaces disagree on the size and coverage of these four marks.
    pub fn face(&mut self, key: Button, [x, y]: [f32; 2], size: f32, colour: u32) -> bool {
        let r = size * 0.41;
        let point = |u: f32, v: f32| [x + r * (1. + u), y + r * v];
        let mut edge = |a, b| self.stroke(a, b, colour, (size * 0.055).max(1.));
        match key {
            Button::South => {
                edge(point(-0.9, -0.9), point(0.9, 0.9));
                edge(point(-0.9, 0.9), point(0.9, -0.9));
            }
            Button::West => {
                for d in [-1., 1.] {
                    edge(point(d, -1.), point(d, 1.));
                    edge(point(-1., d), point(1., d));
                }
            }
            Button::North => {
                edge(point(-1., 0.85), point(1., 0.85));
                for d in [-1., 1.] {
                    edge(point(d, 0.85), point(0., -1.));
                }
            }
            Button::East => {
                let mut last = point(1., 0.);
                for i in 1..=24 {
                    let (v, u) = (std::f32::consts::TAU * i as f32 / 24.).sin_cos();
                    let next = point(u, v);
                    edge(last, next);
                    last = next;
                }
            }
            _ => return false,
        }
        true
    }

    // Last resort if the Windows font service cannot supply even English.
    pub fn fallback(&mut self, [x, y, width]: [f32; 3], text: &str, colour: u32) {
        let unit = (width / (12. * text.len().max(1) as f32)).min(1.3);
        for (i, ch) in text.chars().enumerate() {
            for path in strokes::outline(ch.to_ascii_uppercase()).split_ascii_whitespace() {
                let mut last: Option<[f32; 2]> = None;
                for pair in path.as_bytes().as_chunks::<2>().0 {
                    let a = x + (i as f32 * 12. + strokes::grid(pair[0])) * unit;
                    let b = y + (strokes::grid(pair[1]) - 6.) * unit;
                    if let Some(start) = last {
                        self.stroke(start, [a, b], colour, 0.8);
                    }
                    last = Some([a, b]);
                }
            }
        }
    }
}

#[test]
fn settings_stay_centred_without_stretching() {
    for [w, h] in [
        [3440, 1440],
        [720, 1280],
        [1280, 720],
        [1280, 800],
        [640, 480],
        [1920, 1080],
        [3840, 2160],
        [1366, 768],
    ] {
        let fit = Fit::new([w, h]);
        assert!(fit.offset.iter().all(|&o| o >= -0.001));
        let c = Canvas {
            transform: Fit::new([w, h]),
            vertices: Vec::new(),
        };
        let [a, b] = c.snap([467.35, 179.77]);
        for pixel in [
            a * c.density() + fit.offset[0],
            b * c.density() + fit.offset[1],
        ] {
            assert!((pixel - pixel.round()).abs() < 0.001);
        }
        for [x, y] in [[0., 0.], [640., 360.], [1128., 604.], [1280., 720.]] {
            let point = logical(
                [w, h],
                f64::from(x * fit.scale + fit.offset[0]),
                f64::from(y * fit.scale + fit.offset[1]),
            );
            assert!((point[0] - x).abs() < 0.01 && (point[1] - y).abs() < 0.01);
        }
    }
}
