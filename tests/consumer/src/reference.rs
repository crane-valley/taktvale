//! Independent check for this orthographic camera and two opaque objects.
//! Use the fixture vertices, planar joint angles and original atlas bytes.
use crate::figures::{Figure, SIZE};
use anyhow::{Result, ensure};
use taktvale_view::math::V;

const W: usize = 640;
const H: usize = 360;

fn linear(u: u8) -> f32 {
    let c = f32::from(u) / 255.;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(c: f32) -> u8 {
    let v = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1. / 2.4) - 0.055
    };
    (255. * v).round() as u8
}

fn colour(f: &Figure, p: V, n: V, uv: V) -> [u8; 3] {
    // Each chart leaves a one-pixel gutter, so all four taps stay on its tile.
    let x = uv.0 * SIZE[0] as f32 - 0.5;
    let y = uv.1 * SIZE[1] as f32 - 0.5;
    let n = n.unit();
    let view = (V(0., 0., 5.) - p).unit();
    let rim = 1. - view.dot(n).clamp(0., 1.);
    let bounce = 0.65 + 0.35 * n.1;
    std::array::from_fn(|i| {
        let texel = |dx: usize, dy: usize| {
            linear(f.pixels[4 * ((y as usize + dy) * SIZE[0] as usize + x as usize + dx) + i])
        };
        let row = |dy| texel(0, dy) * (1. - x.fract()) + texel(1, dy) * x.fract();
        let albedo = row(0) * (1. - y.fract()) + row(1) * y.fract();
        srgb(albedo * f.tint[i] * bounce + 0.045 * rim * rim)
    })
}

#[derive(Clone, Copy)]
struct Point {
    at: V,
    normal: V,
    uv: V,
    screen: V,
}

fn edge(a: V, b: V) -> f32 {
    a.0 * b.1 - a.1 * b.0
}

fn paint(f: &Figure, t: f32, image: &mut [[u8; 3]], depth: &mut [f32]) {
    let vertices: Vec<_> = f
        .vertices
        .iter()
        .map(|vertex| {
            let at = f.position(vertex, t);
            Point {
                at,
                normal: f.normal(vertex, t),
                uv: V(vertex.uv[0], vertex.uv[1], 0.),
                screen: V(320. + 166. * at.0, 180. - 166. * at.1, 0.),
            }
        })
        .collect();
    for tri in f.indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|v| vertices[usize::from(v)]);
        let ab = b.screen - a.screen;
        let ac = c.screen - a.screen;
        let area = edge(ab, ac);
        if area >= 0. {
            continue;
        }
        let range = |a: f32, b: f32, c: f32, max| {
            a.min(b).min(c) as usize..(a.max(b).max(c).ceil() as usize).min(max)
        };
        for y in range(a.screen.1, b.screen.1, c.screen.1, H) {
            for x in range(a.screen.0, b.screen.0, c.screen.0, W) {
                let d = V(x as f32 + 0.5, y as f32 + 0.5, 0.) - a.screen;
                let u = edge(d, ac) / area;
                let v = edge(ab, d) / area;
                let w = 1. - u - v;
                if u.min(v).min(w) < 0. {
                    continue;
                }
                let blend = |a: V, b: V, c: V| a * w + b * u + c * v;
                let p = blend(a.at, b.at, c.at);
                let i = y * W + x;
                if p.2 > depth[i] {
                    depth[i] = p.2;
                    image[i] = colour(
                        f,
                        p,
                        blend(a.normal, b.normal, c.normal),
                        blend(a.uv, b.uv, c.uv),
                    );
                }
            }
        }
    }
}

pub fn check(figures: [&Figure; 2], t: f32, rgba: &[u8]) -> Result<[usize; 2]> {
    ensure!(rgba.len() == W * H * 4, "unexpected frame size");
    let mut image = vec![[srgb(0.012), srgb(0.023), srgb(0.046)]; W * H];
    let mut depth = vec![f32::NEG_INFINITY; W * H];
    for f in figures {
        paint(f, t, &mut image, &mut depth);
    }
    let mut errors = [0; 2];
    let mut coverage = [0; 2];
    for (i, (actual, expected)) in rgba.as_chunks::<4>().0.iter().zip(image).enumerate() {
        let side = (i % W) / (W / 2);
        coverage[side] += usize::from(depth[i].is_finite());
        if actual[3] != 255 || actual.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 4) {
            errors[side] += 1;
        }
    }
    // Edge rules, subpixel vertex snapping and finite texture filter precision.
    for i in 0..2 {
        ensure!(
            coverage[i] > 7500 && errors[i] * 1000 <= coverage[i],
            "at {t}s side {i}: {} pixels differ beyond tolerance for {} covered",
            errors[i],
            coverage[i]
        );
    }
    Ok(errors)
}
