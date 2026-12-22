//! Ridgewater's height field in whole global metres. Interpolate the same
//! triangles for vegetation, camera clearance and animal foot placement.
#[derive(Clone, Copy)]
pub struct Site {
    pub y: f32,
    pub trail: f32,
    pub bank: f32,
}
pub fn fade(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn valley(x: i32, z: i32) -> Site {
    let a = f64::from(x);
    let b = f64::from(z);
    let bend = 3.5 * (a * 0.043).sin() + 2.2 * (a * 0.097 + 0.8).sin();
    let channel = (b - 1.5 - bend + 96.).rem_euclid(192.) - 96.;
    let width = 5.8 + 1.3 * (a * 0.122).cos() + 1.5 * (a * 0.069 - 0.41).sin();
    let shore = (channel.abs() - width) as f32;
    let trail = (channel - 12. - (a * 0.158 - 0.4).sin()).abs() as f32;
    let across = (channel.abs() as f32 - 11.).max(0.);
    let wave = (0.45 * (a * 0.132 + b * 0.076).sin()
        + 0.37 * (b * 0.224 - a * 0.041).sin()
        + 0.083 * (b * 0.688 + a * 0.515).cos()
        + 0.043 * (a * 0.371 - b * 0.89).sin()) as f32;
    let ridges = (0.51
        + 0.28 * (a * 0.067 - b * 0.031).cos()
        + 0.26 * (b * 0.111 + a * 0.042).cos()
        + 0.075 * (b * 0.175 - a * 0.32).cos()) as f32;
    let edge = fade((shore + 1.8) / 4.);
    let path = 1. - fade((trail - 0.68) / 1.4);
    let rise = fade(across / 44.) * (4.8 + 16.8 * ridges);
    let y = -0.32 + edge * (0.98 + 0.53 * wave) + rise - 0.07 * path;
    Site {
        y,
        trail,
        bank: shore,
    }
}

pub fn interpolate(x: f32, z: f32, site: impl Fn(i32, i32) -> f32) -> f32 {
    let (i, j) = (x.floor() as i32, z.floor() as i32);
    let (u, v) = (x - i as f32, z - j as f32);
    let h = |a, b| site(i + a, j + b);
    if u + v <= 1. {
        h(0, 0) * (1. - u - v) + h(1, 0) * u + h(0, 1) * v
    } else {
        h(1, 1) * (u + v - 1.) + h(0, 1) * (1. - u) + h(1, 0) * (1. - v)
    }
}

pub fn hash(x: i32, z: i32, seed: u32) -> u32 {
    let a = x as u32;
    let b = z as u32;
    let mut key = a.wrapping_mul(0xb5297a4d) ^ b.wrapping_mul(0x68e31da4) ^ seed;
    key = (key ^ (key >> 15)).wrapping_mul(0x1b56c4e9);
    key ^ (key >> 17)
}
