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
    let column = u;
    let [u, v] = [u % 256, v % 256];
    match layer.pattern {
        Pattern::Bark => {
            let rows = ((cells + 3) / 4).max(2);
            let height = (y as i64 * i64::from(rows) * 256 / size as i64) as i32;
            bark(seed, column, height, cells, rows)
        }
        Pattern::Rock => rock(u, v, at),
        Pattern::Noise => {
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

fn smooth(t: i32) -> i32 {
    t * t * (768 - 2 * t) / 65536
}

fn mix(a: i32, b: i32, t: i32) -> i32 {
    a + (b - a) * t / 256
}

fn bark(seed: u32, u: i32, v: i32, columns: i32, rows: i32) -> i32 {
    // A groove belongs to a boundary shared by two columns. Its centre
    // meanders between rows but stays within a quarter cell of that edge.
    let groove = |col: i32| {
        let at = |row: i32| {
            let bits = hash(seed, col.rem_euclid(columns), row.rem_euclid(rows));
            (bits & 127) as i32 - 64
        };
        col * 256 + mix(at(v / 256), at(v / 256 + 1), smooth(v % 256))
    };
    let nearest = (u + 128) / 256;
    let left = if u < groove(nearest) {
        nearest - 1
    } else {
        nearest
    };
    let lo = groove(left);
    let hi = groove(left + 1);
    let t = (u - lo) * 256 / (hi - lo);
    let ridge = smooth((t.min(256 - t) * 4).min(256));
    let split = (32 - (t - 145).abs()).max(0);
    let strength =
        |row: i32| (hash(seed, left.rem_euclid(columns), row.rem_euclid(rows)) >> 24) as i32;
    let depth = mix(strength(v / 256), strength(v / 256 + 1), smooth(v % 256));
    -256 + ridge * (384 + depth / 2) / 256 - split * depth / 32
}

fn rock(u: i32, v: i32, at: impl Fn(i32, i32) -> u32) -> i32 {
    // A site can lie anywhere in its cell. Our own site and one across
    // the closest edge are within two cells. All omitted sites are farther.
    let [mut first, mut second] = [i32::MAX; 2];
    for y in -2..=2 {
        for x in -2..=2 {
            let bits = at(x, y);
            let dx = u - x * 256 - (bits & 255) as i32;
            let dy = v - y * 256 - ((bits >> 8) & 255) as i32;
            let d = dx * dx + dy * dy;
            if d < first {
                second = first;
                first = d;
            } else {
                second = second.min(d);
            }
        }
    }
    let distance = first.isqrt();
    let gap = second.isqrt() - distance;
    let joint = (25 - gap).max(0);
    (256 - distance - joint * 15).max(-256)
}
