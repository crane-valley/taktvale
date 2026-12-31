//! The ground between the whole metres of a height field.

pub fn fade(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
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
