use super::{Chart, PATCH, STEP, page};
use crate::client::{
    gpu::{Model, Page, Plant},
    grove::{self, spray},
    math::*,
    mesh::*,
};
use std::{f32::consts::TAU, ops::Range};
use taktvale_expedition::wilds::Coord;

const PINE: Range<usize> = 0..4;
const MAPLE: Range<usize> = 4..7;
const TUSSOCK: Range<usize> = 7..10;
const STAR: Range<usize> = 10..13;
const LUPINE: Range<usize> = 13..15;
const FERN: Range<usize> = 15..16;
const REED: Range<usize> = 16..17;
pub const KINDS: usize = REED.end;

const TREE: f32 = 8.;
const PETAL: f32 = 15.;
const ROOT: u32 = 0x4f5e42;

fn blade(m: &mut Mesh, foot: V, way: V, half: f32, tip: V, bent: bool) {
    let side = way.cross(Y).unit() * half;
    let top = foot + way + Y;
    let (root, n) = (V::rgb(ROOT), (Y * 1.3 + way).unit());
    if !bent {
        for (p, c) in [(foot - side, root), (foot + side, root), (top, tip)] {
            m.vertex(p, n, c, PLANT);
        }
        return;
    }
    let (knee, dim) = (foot + way * 0.3 + Y * 0.58, root.blend(tip, 0.6));
    for (p, c) in [
        (foot - side, root),
        (foot + side, root),
        (knee + side * 0.7, dim),
        (foot - side, root),
        (knee + side * 0.7, dim),
        (knee - side * 0.7, dim),
        (knee - side * 0.7, dim),
        (knee + side * 0.7, dim),
        (top, tip),
    ] {
        m.vertex(p, n, c, PLANT);
    }
}

fn tussock(m: &mut Mesh, rng: &mut Noise, blades: usize) {
    let bent = blades > 3;
    for i in 0..blades {
        let way = X.offset(i as f32 * 2.4 + rng.next());
        let tall = rng.between(0.55, 1.);
        let mut one = Mesh::default();
        let half = if bent { 0.07 } else { 0.12 };
        let tip = V::rgb(0xffffff) * rng.between(0.84, 1.08);
        blade(
            &mut one,
            way * 0.22,
            way * rng.between(0.3, 0.8),
            half,
            tip,
            bent,
        );
        grown(m, one, tall)
    }
}

fn grown(m: &mut Mesh, one: Mesh, tall: f32) {
    for v in one.data.as_chunks::<40>().0 {
        let mut v = *v;
        let y = f32::from_ne_bytes([v[4], v[5], v[6], v[7]]) * tall;
        v[4..8].copy_from_slice(&y.to_ne_bytes());
        m.data.extend(v)
    }
}

fn stem(m: &mut Mesh, top: V) {
    let green = 0x71a641;
    m.tri([-X * 0.05, X * 0.05, top], Y, green, PLANT);
    m.tri([-Z * 0.05, Z * 0.05, top], Y, green, PLANT);
}

fn star(m: &mut Mesh, tint: u32, petals: usize) {
    let top = Y + X * 0.15;
    stem(m, top);
    let c = V::rgb(tint);
    for i in 0..petals {
        let d = Z.offset(TAU * i as f32 / petals as f32);
        let side = d.cross(Y) * (0.52 / petals as f32);
        spray(m, top, d * 0.3 + Y * 0.1, side, c * 0.8, c * 1.1, PETAL);
    }
    let heart = top + Y * 0.05;
    m.tri(
        [
            heart - Z * 0.08,
            heart + Z * 0.05 - X * 0.07,
            heart + X * 0.09,
        ],
        Y,
        0xffb912,
        PETAL,
    );
}

fn lupine(m: &mut Mesh, tint: u32, bells: usize) {
    stem(m, Y);
    let c = V::rgb(tint);
    for i in 0..bells {
        let t = i as f32 / bells as f32;
        let d = X.offset(i as f32 * 2.4);
        let wide = 0.34 - 0.24 * t;
        let shade = c.blend(V::rgb(0xffe9ff), t * 0.45);
        spray(
            m,
            Y * (0.4 + 0.6 * t),
            d * wide + Y * 0.09,
            d.cross(Y) * wide * 0.42,
            shade * 0.72,
            shade * 1.12,
            PETAL,
        );
    }
}

fn fern(m: &mut Mesh, fronds: usize) {
    let (dark, light) = (V::rgb(ROOT), V::rgb(0xffffff));
    for i in 0..fronds {
        let d = Z.offset(TAU * i as f32 / fronds as f32 + 0.3);
        let side = d.cross(Y) * 0.17;
        let knee = d * 0.45 + Y * 0.8;
        spray(m, V::default(), knee, side * 0.8, dark, light * 0.8, PLANT);
        spray(
            m,
            knee * 0.8,
            d * 0.6 - Y * 0.1,
            side,
            light * 0.72,
            light,
            PLANT,
        );
    }
}

fn reed(m: &mut Mesh, rng: &mut Noise, blades: usize) {
    tussock(m, rng, blades);
    if blades > 3 {
        let head = Y * 0.94;
        m.taper(V::default(), head, [0.03, 0.02], 3, 0x8c9a4c, PLANT);
        m.taper(head, head + Y * 0.22, [0.07, 0.05], 5, 0x6d4227, PLANT);
    }
}

pub fn models(lean: bool) -> Vec<Model> {
    let model = |shape: &dyn Fn(&mut Mesh, bool)| {
        let mut made = Model::default();
        shape(&mut made.near, !lean);
        shape(&mut made.far, false);
        made
    };
    let seeds = |of: Range<usize>| of.map(|i| i as u32 * 0x9e37 + 71);
    let mut all = Vec::with_capacity(KINDS);
    for i in 0..PINE.len() {
        let h = TREE + i as f32 * 0.01;
        all.push(model(&|m, full| grove::pine(m, V::default(), h, !full)))
    }
    for seed in seeds(MAPLE) {
        let rng = || Noise::seed(seed);
        all.push(model(&|m, full| {
            grove::maple(m, V::default(), &mut rng(), TREE, !full)
        }))
    }
    let few = |full, near| if full { near } else { 3 };
    for seed in seeds(TUSSOCK) {
        all.push(model(&|m, full| {
            tussock(m, &mut Noise::seed(seed), few(full, 6))
        }))
    }
    for tint in [0xffefcd, 0xffbf46, 0xeba2a1] {
        all.push(model(&|m, full| star(m, tint, few(full, 6))))
    }
    for tint in [0x7863c4, 0xb463aa] {
        all.push(model(&|m, full| lupine(m, tint, few(full, 9))))
    }
    all.push(model(&|m, full| fern(m, few(full, 7))));
    all.push(model(&|m, full| reed(m, &mut Noise::seed(5), few(full, 5))));
    all
}

fn pick(rng: &mut Noise, of: &Range<usize>) -> usize {
    of.start + (rng.next() * of.len() as f32) as usize
}

fn tree(of: Range<usize>, plants: &mut [Vec<Plant>], at: V, h: f32, rng: &mut Noise) {
    let height = h / TREE;
    plants[pick(rng, &of)].push(Plant {
        at,
        width: height * rng.between(0.84, 1.12),
        height,
        yaw: rng.next() * TAU,
        tint: rng.choice(&[0xffffff, 0xeef4e4, 0xf6eeda]),
    })
}

pub fn pine(plants: &mut [Vec<Plant>], at: V, h: f32, rng: &mut Noise) {
    tree(PINE, plants, at, h, rng)
}

pub fn maple(plants: &mut [Vec<Plant>], at: V, h: f32, rng: &mut Noise) {
    tree(MAPLE, plants, at, h, rng)
}

pub fn grove(m: &mut Mesh, plants: &mut [Vec<Plant>], chart: &Chart, [x, z]: Coord) {
    let mut rng = Noise::seed(chart.hash(x, z));
    let place = |rng: &mut Noise| {
        let [u, v] = [x, z].map(|v| v as f32 + rng.next() * STEP as f32);
        let near = [u, v].map(|v| v.round() as i32);
        (u, v, near, chart.site(near[0], near[1]))
    };
    for i in 0..17 {
        let (u, v, near, s) = place(&mut rng);
        let h = rng.between(4.3, 11.7);
        let crowded = s.bank < 1.3 || s.trail < 3. || s.bank < 12. && i > 5;
        if crowded || chart.reserved(u, v, 3.2) {
            continue;
        }
        let at = chart.on(V(u, 0., v));
        let mut own = Noise::seed(chart.hash(near[0], near[1]) ^ 0x1704644d);
        if i % 5 == 0 {
            maple(plants, at, h * 0.88, &mut own)
        } else {
            pine(plants, at, h, &mut own)
        }
    }
    for i in 0..11 {
        let (u, v, _, s) = place(&mut rng);
        let r = rng.between(0.31, 0.75) + s.y.clamp(0., 9.) * rng.between(0.07, 0.38);
        let tint = rng.choice(&[0x85776b, 0x5b6766, 0x81817a, 0x646764]);
        if chart.reserved(u, v, 2.7) || s.trail < 2.1 {
            continue;
        }
        let at = chart.on(V(u, 0., v));
        let rise = r * if i < 3 && s.y > 4. { 2.1 } else { 0.83 };
        m.stone(at, V(r * 1.31, rise, r * 0.9), 6, tint, STONE);
        if i % 3 == 0 {
            let beside = at + X * r + Z * 0.53;
            m.stone(
                beside,
                V(r * 0.43, rise * 0.64, r * 0.48),
                5,
                0x70665c,
                STONE,
            );
        }
    }
}

fn stalk(plants: &mut [Vec<Plant>], at: V, wet: bool, i: usize, rng: &mut Noise) {
    let yaw = rng.next() * TAU;
    let r = rng.between(0.81, 1.22);
    let (kind, h, w, tint) = if wet {
        (
            REED,
            0.62,
            0.34,
            rng.choice(&[0x78a157, 0xa9bc52, 0xb69549]),
        )
    } else if i.is_multiple_of(31) {
        (
            FERN,
            0.51,
            0.43,
            rng.choice(&[0x709d38, 0x9fb741, 0x739f46]),
        )
    } else if i.is_multiple_of(23) {
        (LUPINE, 0.56, 0.3, 0xffffff)
    } else if i % 6 == 3 {
        (STAR, 0.31, 0.24, 0xffffff)
    } else {
        let green = [0xa2ba43, 0x859d37, 0xd2b14e, 0x95b74e, 0x77ac4c];
        (TUSSOCK, rng.between(0.13, 0.34), 0.25, rng.choice(&green))
    };
    plants[pick(rng, &kind)].push(Plant {
        at,
        width: w * r,
        height: h * r,
        yaw,
        tint,
    })
}

pub fn field(chart: &Chart, key: Coord, lean: bool) -> Page {
    let [x, z] = key.map(|v| v * PATCH);
    let mut m = Mesh::default();
    let mut plants = vec![vec![]; KINDS];
    let seed = chart.hash(x, z);
    let mut rng = Noise::seed(seed ^ 0xd1b54a35);
    for i in 0..if lean { 345 } else { 1060 } {
        let mut own = Noise::seed(seed.wrapping_add((i as u32).wrapping_mul(0x68e31da4)));
        let [u, v] = [x, z].map(|v| v as f32 + rng.next() * PATCH as f32);
        let s = chart.site(u.round() as i32, v.round() as i32);
        let at = chart.on(V(u, 0., v));
        if i % 19 == 0 {
            let r = own.between(0.035, 0.17);
            let tint = own.choice(&[0x88867a, 0xae9b80, 0x5f6658, 0xb5ab9c]);
            m.stone(at, V(1.6 * r, 0.63 * r, r), 4, tint, STONE);
        }
        if chart.reserved(u, v, 0.) || at.1 < 0.02 || s.trail < 0.88 + own.next() * 0.54 {
            continue;
        }
        stalk(&mut plants, at - Y * 0.023, s.bank < 1.75, i, &mut own)
    }
    page(m, plants, [x, z], PATCH, 1.)
}
