use super::{LAKE, radial};
use std::f32::consts::TAU;
use taktvale_bellback::{
    math::{V, X, Y, Z},
    mesh::{Mesh, Noise, PLANT, STONE, TURF, WATER, WOOD},
};

pub(super) fn lake(m: &mut Mesh) {
    const SIDES: usize = 96;
    let rings = [
        (0., 0x173440),
        (32., 0x1a3943),
        (75., 0x233b4a),
        (127., 0x2c4050),
    ];
    let vertex = |mesh: &mut Mesh, (r, colour): (f32, u32), i: usize| {
        let a = TAU * i as f32 / SIDES as f32;
        let p = radial(a) * r + Y * LAKE;
        let tint = V::rgb(colour).blend(V::rgb(0x345050), 0.10 * (a - 2.1).cos().max(0.));
        mesh.vertex(p, Y, tint, WATER);
    };
    for section in rings.windows(2) {
        let (inner, outer) = (section[0], section[1]);
        for i in 0..SIDES {
            vertex(m, inner, i);
            vertex(m, outer, i + 1);
            vertex(m, outer, i);
            if inner.0 > 0. {
                vertex(m, inner, i);
                vertex(m, inner, i + 1);
                vertex(m, outer, i + 1);
            }
        }
    }
}

pub(super) struct Shore {
    centre: V,
    extent: (f32, f32),
    surface: Vec<[V; 3]>,
}

impl Shore {
    fn height(&self, x: f32, z: f32) -> Option<f32> {
        if (x - self.centre.0).abs() > 1.08 * self.extent.0
            || (z - self.centre.2).abs() > 1.08 * self.extent.1
        {
            return None;
        }
        let wedge = |a: V, b: V| a.0 * b.2 - a.2 * b.0;
        self.surface
            .iter()
            .filter_map(|&[a, b, c]| {
                let p = V(x, 0., z) - a;
                let det = wedge(b - a, c - a);
                if det.abs() < 1e-5 {
                    return None;
                }
                let v = wedge(p, c - a) / det;
                let w = wedge(b - a, p) / det;
                let u = 1. - v - w;
                (u >= -0.0001 && v >= -0.0001 && w >= -0.0001)
                    .then_some(a.1 * u + b.1 * v + c.1 * w)
            })
            .max_by(f32::total_cmp)
    }
}

fn rooted(shores: &[Shore], x: f32, z: f32) -> Option<V> {
    shores
        .iter()
        .filter_map(|s| s.height(x, z))
        .max_by(f32::total_cmp)
        .filter(|&y| y > LAKE + 0.10)
        .map(|y| V(x, y - 0.065, z))
}

fn outside_court(p: V, radius: f32) -> bool {
    p.0.abs().max(p.2.abs()) - radius >= 15.01
}

fn island(m: &mut Mesh, p: V, sx: f32, sz: f32, weight: f32, seed: u32) -> Shore {
    const SIDES: usize = 28;
    let mut rng = Noise::seed(seed);
    let mut shore = Shore {
        centre: p,
        extent: (sx, sz),
        surface: Vec::with_capacity(9 * SIDES),
    };
    let coast: [f32; SIDES] = std::array::from_fn(|_| rng.between(0.80, 1.07));
    let rims = [
        (1., -0.26),
        (0.94, 0.26),
        (0.79, 0.91),
        (0.58, 1.51),
        (0.34, 1.84),
    ];
    let at = |profile: (f32, f32), i: usize| {
        let i = i % SIDES;
        let a = TAU * i as f32 / SIDES as f32;
        let r = radial(a) * (profile.0 * coast[i]);
        p + V(
            r.0 * sx,
            profile.1 * weight + 0.06 * (a * 5.).sin(),
            r.2 * sz,
        )
    };
    let shades = [
        [0x373e3c, 0x414847, 0x343b39],
        [0x4c4c45, 0x53544b, 0x3e413c],
        [0x41463b, 0x4a4b3e, 0x3b4638],
        [0x3a4631, 0x444b35, 0x383f31],
    ];
    for (row, pair) in rims.windows(2).enumerate() {
        for i in 0..SIDES {
            let [a, b, c, d] = [
                at(pair[0], i),
                at(pair[0], i + 1),
                at(pair[1], i + 1),
                at(pair[1], i),
            ];
            shore.surface.extend([[a, b, c], [a, c, d]]);
            m.quad(
                [a, b, c, d],
                Y + (a - p).unit() * 0.52,
                rng.choice(&shades[row]),
                if row < 3 { STONE } else { TURF },
            );
        }
    }
    for i in 0..SIDES {
        let triangle = [at(rims[4], i), at(rims[4], i + 1), p + Y * (1.87 * weight)];
        shore.surface.push(triangle);
        m.tri(triangle, Y, rng.choice(&shades[3]), TURF);
    }
    for i in 0..21 {
        let a = TAU * (i as f32 + rng.between(0., 0.7)) / 21.;
        let r = radial(a) * rng.between(0.63, 0.93);
        let x = p.0 + sx * r.0;
        let z = p.2 + sz * r.2;
        let Some(y) = shore.height(x, z) else {
            continue;
        };
        let q = V(x, y.max(LAKE - 0.20), z);
        let size = rng.between(0.50, if i % 6 == 0 { 3.60 } else { 1.55 }) * weight.sqrt();
        if outside_court(q, size) {
            crag(m, q, size, &mut rng);
        }
    }
    shore
}

fn crag(m: &mut Mesh, p: V, size: f32, rng: &mut Noise) {
    let shades = [0x3e423e, 0x515047, 0x424641, 0x55544a, 0x3a413e];
    m.stone(
        p + Y * (size * 0.10),
        V(size, size * 0.61, size * 0.72),
        6,
        rng.choice(&shades),
        STONE,
    );
    m.stone(
        p + X * (size * 0.37) - Z * (size * 0.23),
        V(size * 0.61, size * 0.36, size * 0.41),
        6,
        rng.choice(&shades),
        STONE,
    );
}

// Each distance band is a folded rock ridge, with an opening for the north lake saddle.
fn ridge(m: &mut Mesh, middle: V, width: f32, height: f32, shade: [u32; 3], seed: u32) {
    const SAMPLES: usize = 37;
    let mut rng = Noise::seed(seed);
    let outward = V(middle.0, 0., middle.2).unit();
    let across = Y.cross(outward);
    let crest = rng.between(0.34, 0.65);
    let shelf = rng.between(0.15, 0.89);
    let shoulder = |x: f32, ridge: f32, span: f32| {
        let t = (1. - ((x - ridge) / span).abs()).max(0.);
        t * t * (3. - 2. * t)
    };
    let asymmetry = rng.between(0.56, 0.91);
    let height_at: [f32; SAMPLES] = std::array::from_fn(|i| {
        let x = i as f32 / (SAMPLES - 1) as f32;
        let span = if x < crest { 0.54 } else { 0.43 };
        let dome = shoulder(x, crest, span);
        let spur = shoulder(x, shelf, 0.29) * asymmetry;
        let envelope = (std::f32::consts::PI * x).sin().max(0.).powf(0.42);
        let erosion = 0.064 * (x * 26. + seed as f32).sin() + 0.034 * (x * 41.1).cos();
        envelope * (0.13 + 0.63 * dome.max(spur) + erosion)
    });
    let layer = |row: usize, i: usize| {
        let x = 2. * i as f32 / (SAMPLES - 1) as f32 - 1.;
        let h = height * height_at[i];
        let (distance, factor) =
            [(-13., 0.), (-7.8, 0.30), (-3.7, 0.64), (2.8, 1.), (9.0, 0.)][row];
        middle
            + across * (x * width * 0.5)
            + outward * (distance + 1.18 * (x * 19. + row as f32).sin())
            + Y * (LAKE - 0.27 + factor * h)
    };
    for row in 0..4 {
        for i in 0..SAMPLES - 1 {
            let [a, b, c, d] = [
                layer(row, i),
                layer(row, i + 1),
                layer(row + 1, i + 1),
                layer(row + 1, i),
            ];
            let (first, second) = (rng.choice(&shade), rng.choice(&shade));
            m.tri([a, b, c], Y, first, STONE);
            m.tri([a, c, d], Y, second, STONE);
        }
    }
}

pub(super) fn shores(m: &mut Mesh) -> Vec<Shore> {
    const FAR: [u32; 3] = [0x2e3948, 0x354353, 0x394a58];
    const MIDDLE: [u32; 3] = [0x243b40, 0x2b4348, 0x334744];
    for (i, (x, z, width, height)) in [
        (-40., -97., 63., 42.),
        (40., -99., 67., 40.),
        (86., -55., 54., 34.),
        (102., 14., 44., 21.),
        (71., 74., 63., 21.),
        (-4., 97., 66., 24.),
        (-68., 75., 63., 29.),
        (-97., 12., 53., 28.),
        (-82., -53., 67., 34.),
    ]
    .into_iter()
    .enumerate()
    {
        ridge(m, V(x, 0., z), width, height, FAR, 103 + 177 * i as u32);
    }
    for (i, (x, z, width, height)) in [
        (-42., -64., 44., 20.),
        (44., -65., 46., 21.),
        (-65., -15., 39., 19.),
        (64., -16., 34., 16.),
        (-61., 37., 41., 15.),
        (67., 43., 40., 14.),
    ]
    .into_iter()
    .enumerate()
    {
        ridge(m, V(x, 0., z), width, height, MIDDLE, 1401 + 87 * i as u32);
    }
    let mut shores = Vec::new();
    for (i, (x, z, a, b, lift)) in [
        (-15.2, -38.7, 17.8, 10.6, 0.82),
        (13.2, -38.5, 13.2, 10.6, 0.82),
        (-28.7, 3.3, 9.0, 12.8, 1.07),
        (-23.5, -12.7, 6.45, 5.65, 0.91),
        (-31.1, -13.5, 3.6, 3.2, 0.59),
        (19.3, -9.4, 3.2, 4.1, 0.72),
        (29.1, 3.1, 9.1, 11.3, 0.96),
        (-35., 29., 14.4, 6.8, 0.91),
        (27., 34.2, 10.3, 6.6, 0.83),
        (35., -18., 10.8, 8.1, 1.11),
        (-43.8, -43.5, 17.3, 11.8, 1.57),
        (42., -42.8, 13.5, 7.8, 1.44),
        (-18., 41., 15.8, 8.1, 0.94),
    ]
    .into_iter()
    .enumerate()
    {
        shores.push(island(m, V(x, LAKE, z), a, b, lift, 91 + 49 * i as u32));
    }
    shores
}

fn foliage(
    m: &mut Mesh,
    at: V,
    radius: f32,
    size: f32,
    count: usize,
    tones: &[u32],
    rng: &mut Noise,
) {
    for _ in 0..count {
        let a = rng.between(0., TAU);
        let r = radius * rng.next().sqrt();
        let p = at + radial(a) * r + Y * rng.between(-0.42, 0.56) * radius;
        let right = X.offset(rng.between(0., TAU));
        let front = right.cross(Y);
        let stem = (front + Y * rng.between(-0.68, 0.87)).unit();
        let normal = stem.cross(right).unit();
        let scale = size * rng.between(0.67, 1.26);
        let q = p - stem * (scale * 0.63);
        let tip = p + stem * scale;
        let mid = p + normal * (scale * 0.20);
        let side = right * scale * 0.64;
        let color = rng.choice(tones);
        m.tri([q, p - side, mid], normal, color, PLANT);
        m.tri([p - side, tip, mid], normal, color, PLANT);
        m.tri([mid, p + side, q], normal, rng.choice(tones), PLANT);
        m.tri([mid, tip, p + side], normal, rng.choice(tones), PLANT);
    }
}

const MAPLES: [[u32; 6]; 3] = [
    [0x991a12, 0x6e100b, 0xa72511, 0xc4390f, 0x9c2e10, 0xb75317],
    [0xae4f16, 0xc86610, 0xcf7e15, 0xa44a14, 0xb68b20, 0x965d1f],
    [0x6c1518, 0x93251d, 0xb02216, 0xa23116, 0x8f4420, 0xa54a24],
];

fn maple(m: &mut Mesh, root: V, height: f32, seed: u32, hue: usize) {
    let mut rng = Noise::seed(seed);
    let curl = radial(rng.between(0., TAU));
    let a = root + Y * (height * 0.33) + curl * (height * 0.07);
    let b = root + Y * (height * 0.64) + curl * (height * 0.17);
    m.taper(root, a, [height * 0.062, height * 0.040], 8, 0x4f3b2c, WOOD);
    m.taper(a, b, [height * 0.043, height * 0.025], 7, 0x574232, WOOD);
    m.taper(
        b,
        b + Y * (height * 0.27),
        [height * 0.027, height * 0.004],
        6,
        0x56402e,
        WOOD,
    );
    for i in 0..7 {
        let a0 = i as f32 * 2.3999 + rng.between(-0.36, 0.36);
        let outward = radial(a0);
        let side = outward.cross(Y);
        let pivot = a.blend(b, rng.between(0.09, 0.89));
        let limb = pivot + outward * (height * rng.between(0.16, 0.28)) + Y * (height * 0.14);
        let crown = limb
            + outward * (height * rng.between(0.10, 0.21))
            + Y * (height * rng.between(0.14, 0.22));
        m.taper(
            pivot,
            limb,
            [height * 0.023, height * 0.014],
            6,
            0x513a2d,
            WOOD,
        );
        m.taper(
            limb,
            crown,
            [height * 0.015, height * 0.004],
            5,
            0x62452f,
            WOOD,
        );
        for j in [-1., 0., 1.] {
            let fork =
                crown + side * (j * height * 0.125) + Y * (height * rng.between(-0.04, 0.072));
            m.taper(
                limb.blend(crown, 0.54),
                fork,
                [height * 0.006, height * 0.0015],
                5,
                0x6d5039,
                WOOD,
            );
            foliage(
                m,
                fork,
                height * 0.178,
                height * 0.042,
                35,
                &MAPLES[hue % MAPLES.len()],
                &mut rng,
            );
        }
    }
}

fn pine(m: &mut Mesh, root: V, h: f32, seed: u32) {
    const TONES: [u32; 5] = [0x1c342d, 0x233e30, 0x2a4636, 0x20382e, 0x2b4331];
    let mut rng = Noise::seed(seed);
    let lean = radial(rng.between(0., TAU)) * (0.064 * h);
    m.taper(
        root,
        root + Y * h + lean,
        [h * 0.024, h * 0.004],
        7,
        0x3d352b,
        WOOD,
    );
    for tier in 0..6 {
        let u = (tier as f32 / 6. + rng.between(-0.014, 0.020)).max(0.);
        let at = root + Y * (h * (0.23 + u * 0.68)) + lean * u;
        let radius = h * (0.237 - u * 0.17) * rng.between(0.84, 1.13);
        let angle = rng.between(0., TAU);
        let skirt: [V; 11] = std::array::from_fn(|i| {
            at + radial(angle + TAU * i as f32 / 11.) * (radius * rng.between(0.68, 1.22))
                + Y * (radius * rng.between(-0.35, -0.11))
        });
        let shoulders = skirt.map(|v| v.blend(at, 0.54) + Y * (radius * 0.28));
        let leader = at + Y * (h * 0.27) + lean * 0.22;
        for i in 0..11 {
            let next = (i + 1) % 11;
            m.quad(
                [skirt[i], skirt[next], shoulders[next], shoulders[i]],
                Y,
                rng.choice(&TONES),
                PLANT,
            );
            m.tri(
                [shoulders[i], shoulders[next], leader],
                Y,
                rng.choice(&TONES),
                PLANT,
            );
            m.tri([at - Y * 0.14, skirt[next], skirt[i]], -Y, 0x172a27, PLANT);
        }
    }
}

pub(super) fn groves(m: &mut Mesh, shores: &[Shore]) {
    for (i, (x, z, height)) in [
        (-23.1, -12.4, 8.9),
        (-24.4, -34.5, 7.9),
        (-11.4, -43.2, 7.6),
        (7.4, -33.2, 6.8),
        (20.6, -34.8, 8.7),
        (23.4, 2.4, 7.6),
        (-25.2, 8.2, 7.2),
        (34.4, -21.4, 7.8),
        (-38.8, -40.5, 7.2),
        (-38.5, 29.4, 5.9),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(p) = rooted(shores, x, z) {
            maple(m, p, height, 2305 + 127 * i as u32, i % 3);
        }
    }
    let mut rng = Noise::seed(0xe7a5_8d18);
    for (x, z, half, as_far, count) in [
        (-24.8, -43.7, 7.2, 4.7, 14),
        (16.2, -44.2, 7.9, 4.8, 13),
        (-32.2, 2.3, 4.0, 6.7, 8),
        (30.6, 6.4, 4.2, 7.0, 9),
        (-44.1, -44.0, 11.0, 7.0, 19),
        (43.0, -42.7, 8.0, 5.2, 14),
        (-20.0, 41.2, 10.0, 3.6, 9),
        (35.9, -17.8, 6.4, 5.1, 15),
        (-25.3, -14.0, 3.5, 3.0, 4),
    ] {
        for i in 0..count {
            let x = x + rng.between(-half, half);
            let z = z + rng.between(-as_far, as_far);
            let h = rng.between(2.9, 9.5);
            let seed = 61 + (rng.next() * 80_219.) as u32 + i;
            if let Some(p) = rooted(shores, x, z).filter(|&p| outside_court(p, h * 0.31)) {
                pine(m, p, h, seed);
            }
        }
    }

    let undergrowth = [0x33482c, 0x424930, 0x594f2f, 0x6c4125, 0x4e562f];
    for shore in shores {
        for _ in 0..31 {
            let a = rng.between(0., TAU);
            let r = rng.between(0.49, 0.87);
            let p = shore.centre
                + V(
                    a.cos() * r * shore.extent.0,
                    0.,
                    a.sin() * r * shore.extent.1,
                );
            let Some(feet) = rooted(shores, p.0, p.2).filter(|&p| outside_court(p, 1.45)) else {
                continue;
            };
            let size = rng.between(0.26, 0.65);
            for i in 0..3 {
                let q = feet + radial(i as f32 * 2.4 + a) * (size * 0.43);
                m.stone(
                    q + Y * size * 0.39,
                    V(size, size * 0.54, size * 0.77),
                    5,
                    rng.choice(&undergrowth),
                    PLANT,
                );
            }
        }
    }
}
