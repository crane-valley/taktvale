use crate::{Layer, Pattern};

// Interpolate in fixed point. Only the lattice indices wrap, never the
// displacement from a pixel to a cell on the other side of the seam.
fn hash(seed: u32, x: i32, y: i32) -> u32 {
    let mut v = seed ^ (x as u32).wrapping_mul(0x85ebca6b) ^ (y as u32).wrapping_mul(0xc2b2ae35);
    v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
    v = (v ^ (v >> 15)).wrapping_mul(0x846ca68b);
    v ^ (v >> 16)
}

pub(super) fn sample(layer: &Layer, seed: u32, x: usize, y: usize, size: usize) -> i32 {
    let cells = i32::from(layer.cells);
    let coord = |p: usize| ((p as i64 * i64::from(cells) * 256) / size as i64) as i32;
    let [u, v] = [coord(x), coord(y)];
    let at = |a: i32, b: i32| {
        hash(
            seed,
            (u / 256 + a).rem_euclid(cells),
            (v / 256 + b).rem_euclid(cells),
        )
    };
    let [u, v] = [u % 256, v % 256];
    match layer.pattern {
        Pattern::Noise => {
            let smooth = |t: i32| t * t * (768 - 2 * t) / 65536;
            let mix = |a, b, t| a + (b - a) * t / 256;
            let value = |x, y| (at(x, y) >> 23) as i32 - 256;
            let row = |y| mix(value(0, y), value(1, y), smooth(u));
            mix(row(0), row(1), smooth(v))
        }
        Pattern::Grains => {
            let mut peak = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let bits = at(dx, dy);
                    let a = u - dx * 256 - (bits & 255) as i32;
                    let b = v - dy * 256 - ((bits >> 8) & 255) as i32;
                    let radius = 40 + ((bits >> 16) & 63) as i32;
                    let h = radius * radius - a * a - b * b;
                    if h > 0 {
                        peak = peak.max(h * 256 / (radius * radius));
                    }
                }
            }
            peak
        }
    }
}
