//! Hand-built silhouettes for the Timber Crossing clearing.
use crate::mesh::{CLOTH, GLOW, GOLD, Mesh, PLANT, STONE, WOOD};
use crate::vector::{V, X, Y, Z};

const TILE: [u32; 9] = [
    0x9a422e, 0xaf5338, 0xc16a47, 0x874232, 0xb65c43, 0xc77751, 0x95473b, 0xa94b37, 0xd2885c,
];
const TIMBER: [u32; 6] = [0x86523a, 0xa36b47, 0x985f41, 0xb6754c, 0x8e563a, 0xa16243];
const MASONRY: [u32; 5] = [0x646a66, 0x77736b, 0x8e8979, 0x545b59, 0x73665e];
const DARK: u32 = 0x4f322a;
const TRIM: u32 = 0xd29559;
const AMBER: u32 = 0xffc274;
const TEAL: u32 = 0x297b78;
const TAU: f32 = std::f32::consts::TAU;

fn salt(mut value: u32) -> u32 {
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb352d);
    value ^ (value >> 15)
}

fn tint(colors: &[u32], index: u32) -> u32 {
    colors[salt(index) as usize % colors.len()]
}

fn noise(index: u32) -> f32 {
    (salt(index) & 1023) as f32 / 1023.
}

fn valid(base: V, size: V) -> bool {
    base.array().into_iter().all(f32::is_finite)
        && size.array().into_iter().all(|v| v.is_finite() && v > 0.)
        && (base + size).array().into_iter().all(f32::is_finite)
        && (base - size).array().into_iter().all(f32::is_finite)
}

#[derive(Clone, Copy)]
struct Cabin {
    origin: V,
    size: V,
}

impl Cabin {
    fn scale(self, p: V) -> V {
        V(p.0 * self.size.0, p.1 * self.size.1, p.2 * self.size.2)
    }

    fn at(self, p: V) -> V {
        self.origin + self.scale(p)
    }

    fn box_at(self, mesh: &mut Mesh, p: V, extent: V, colour: u32, material: f32) {
        mesh.block(self.at(p), self.scale(extent), colour, material);
    }

    fn face(self, mesh: &mut Mesh, points: [V; 4], out: V, colour: u32, material: f32) {
        mesh.quad(points.map(|p| self.at(p)), out, colour, material);
    }

    fn triangle(self, mesh: &mut Mesh, points: [V; 3], out: V, colour: u32, material: f32) {
        mesh.tri(points.map(|p| self.at(p)), out, colour, material);
    }

    fn trim(self, mesh: &mut Mesh, a: V, b: V, radius: f32, colour: u32, material: f32) {
        let radius = radius * self.size.0.min(self.size.1).min(self.size.2);
        mesh.rod(self.at(a), self.at(b), radius, colour, material);
    }
}

fn shingles(
    mesh: &mut Mesh,
    cabin: Cabin,
    rows: u32,
    columns: i32,
    seed: u32,
    point: impl Fn(f32, f32) -> V,
) {
    cabin.face(
        mesh,
        [
            point(0., -0.5),
            point(0., 0.5),
            point(1., 0.5),
            point(1., -0.5),
        ],
        Y,
        0x673b31,
        WOOD,
    );
    let count = columns as f32;
    for row in 0..rows {
        let start = row as f32 / rows as f32;
        let end = ((row as f32 + 1.19) / rows as f32).min(0.998);
        let lift = Y * (0.006 + (rows - row) as f32 * 0.0013);
        let stagger = if row % 2 == 0 { 0.35 } else { 0. };
        for col in -1..columns {
            let index = seed + row * 23 + (col + 1) as u32;
            let left = ((col as f32 + stagger + 0.014) / count - 0.5).max(-0.498);
            let right = ((col as f32 + stagger + 0.986) / count - 0.5).min(0.498);
            if left >= right {
                continue;
            }
            let short = (end - 0.023 * noise(index)).max(start + 0.045);
            let a = point(start, left) + lift;
            let b = point(start, right) + lift;
            let d = point(short, right) + lift;
            let e = point(short, left) + lift;
            cabin.face(mesh, [a, b, d, e], Y, tint(&TILE, index), WOOD);
            let lip = Y * 0.006;
            cabin.face(mesh, [e, d, d - lip, e - lip], e - a, 0x703d31, WOOD);
        }
    }
}

fn panel(
    mesh: &mut Mesh,
    c: Cabin,
    centre: V,
    local_axes: [V; 2],
    half: [f32; 2],
    colour: u32,
    material: f32,
) {
    let [side, normal] = local_axes;
    let x = side * half[0];
    let y = Y * half[1];
    c.face(
        mesh,
        [
            centre - x - y,
            centre + x - y,
            centre + x + y,
            centre - x + y,
        ],
        normal,
        colour,
        material,
    );
}

fn window(mesh: &mut Mesh, c: Cabin, centre: V, axes: [V; 2], half: [f32; 2]) {
    let [side, out] = axes;
    let [w, h] = half;
    panel(mesh, c, centre, axes, [w, h], DARK, WOOD);
    panel(
        mesh,
        c,
        centre + out * 0.005,
        axes,
        [w * 0.90, h * 0.88],
        TRIM,
        WOOD,
    );
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            let p = centre + out * 0.010 + side * (x * w * 0.44) + Y * (y * h * 0.43);
            let colour = if x + y > 0. { 0xffdf99 } else { AMBER };
            panel(mesh, c, p, axes, [w * 0.36, h * 0.34], colour, GLOW);
        }
    }
    let sill = centre - Y * (h + 0.004) + out * 0.011;
    let extent = if out == X {
        V(0.032, 0.012, 2.23 * w)
    } else {
        V(2.23 * w, 0.012, 0.032)
    };
    c.box_at(mesh, sill, extent, DARK, WOOD);
}

pub fn shelter(mesh: &mut Mesh, base: V, size: V) {
    if !valid(base, size) {
        return;
    }
    let c = Cabin { origin: base, size };
    c.box_at(
        mesh,
        V(0., 0.042, 0.),
        V(0.92, 0.084, 0.90),
        MASONRY[0],
        STONE,
    );
    for row in 0..2 {
        let y = 0.023 + row as f32 * 0.040;
        for i in 0..6 {
            let x = (i as f32 + 0.5) * 0.148 - 0.444;
            let z = (i as f32 + 0.5) * 0.145 - 0.435;
            c.box_at(
                mesh,
                V(x, y, 0.455),
                V(0.139, 0.034, 0.025),
                tint(&MASONRY, row * 9 + i),
                STONE,
            );
            c.box_at(
                mesh,
                V(0.464, y, z),
                V(0.023, 0.033, 0.135),
                tint(&MASONRY, row * 23 + i + 38),
                STONE,
            );
        }
    }
    c.box_at(mesh, V(0., 0.360, 0.), V(0.86, 0.56, 0.84), TIMBER[0], WOOD);
    for row in 0..9 {
        let y = 0.112 + row as f32 * 0.060;
        let front = tint(&TIMBER, row + 2);
        let side = tint(&TIMBER, row + 37);
        for sign in [-1., 1.] {
            c.box_at(
                mesh,
                V(0., y, sign * 0.425),
                V(0.861, 0.056, 0.026),
                front,
                WOOD,
            );
            c.box_at(
                mesh,
                V(sign * 0.434, y, 0.),
                V(0.024, 0.055, 0.838),
                side,
                WOOD,
            );
        }
    }
    for x in [-0.428, 0.428] {
        for z in [-0.419, 0.419] {
            c.box_at(mesh, V(x, 0.360, z), V(0.079, 0.565, 0.087), DARK, WOOD);
        }
    }

    for sign in [-1., 1.] {
        let out = Z * sign;
        let z = sign * 0.424;
        c.triangle(
            mesh,
            [V(-0.43, 0.63, z), V(0.43, 0.63, z), V(0., 0.892, z)],
            out,
            0xb57d53,
            WOOD,
        );
        c.box_at(mesh, V(0., 0.640, z), V(0.91, 0.036, 0.053), DARK, WOOD);
        let trim_z = sign * 0.480;
        c.trim(
            mesh,
            V(-0.477, 0.645, trim_z),
            V(0., 0.904, trim_z),
            0.018,
            DARK,
            WOOD,
        );
        c.trim(
            mesh,
            V(0., 0.904, trim_z),
            V(0.477, 0.645, trim_z),
            0.018,
            DARK,
            WOOD,
        );
        let gable = V(0., 0.736, sign * 0.432);
        window(mesh, c, gable, [X, out], [0.101, 0.050]);
        for x in [-1., 1.] {
            c.trim(
                mesh,
                V(x * 0.187, 0.688, sign * 0.450),
                V(x * 0.273, 0.706, sign * 0.449),
                0.012,
                TRIM,
                WOOD,
            );
        }
        shingles(mesh, c, 7, 11, if sign > 0. { 100 } else { 460 }, |t, z| {
            V(sign * 0.498 * t, 0.900 - 0.253 * t, z)
        });
        c.box_at(
            mesh,
            V(sign * 0.428, 0.650, 0.),
            V(0.080, 0.068, 0.879),
            DARK,
            WOOD,
        );
        c.box_at(
            mesh,
            V(sign * 0.479, 0.644, 0.),
            V(0.035, 0.027, 0.991),
            DARK,
            WOOD,
        );
    }
    c.trim(
        mesh,
        V(0., 0.920, -0.485),
        V(0., 0.920, 0.485),
        0.023,
        0xb65e3f,
        WOOD,
    );
    front(mesh, c);
    right_gable(mesh, c);
    chimney(mesh, c);
}

fn front(mesh: &mut Mesh, c: Cabin) {
    c.box_at(
        mesh,
        V(-0.034, 0.263, 0.449),
        V(0.471, 0.359, 0.046),
        DARK,
        WOOD,
    );
    for i in 0..5 {
        let x = i as f32 * 0.076 - 0.186;
        c.box_at(
            mesh,
            V(x, 0.252, 0.472),
            V(0.073, 0.313, 0.022),
            tint(&TIMBER, i + 70),
            WOOD,
        );
    }
    for y in [0.171, 0.351] {
        c.box_at(
            mesh,
            V(-0.034, y, 0.486),
            V(0.389, 0.014, 0.012),
            DARK,
            WOOD,
        );
    }
    c.box_at(
        mesh,
        V(0.090, 0.265, 0.490),
        V(0.028, 0.012, 0.016),
        0xe7b966,
        GOLD,
    );
    c.box_at(
        mesh,
        V(-0.034, 0.053, 0.467),
        V(0.508, 0.054, 0.064),
        MASONRY[3],
        STONE,
    );

    c.trim(
        mesh,
        V(0.303, 0.411, 0.437),
        V(0.303, 0.411, 0.482),
        0.012,
        DARK,
        WOOD,
    );
    c.trim(
        mesh,
        V(0.303, 0.412, 0.480),
        V(0.303, 0.372, 0.480),
        0.009,
        DARK,
        WOOD,
    );
    c.box_at(
        mesh,
        V(0.303, 0.345, 0.478),
        V(0.083, 0.055, 0.035),
        AMBER,
        GLOW,
    );
    for y in [0.313, 0.376] {
        c.box_at(mesh, V(0.303, y, 0.478), V(0.101, 0.014, 0.041), DARK, WOOD);
    }

    let a = V(-0.392, 0.518, 0.478);
    let b = V(-0.230, 0.512, 0.478);
    let d = V(-0.232, 0.388, 0.484);
    let e = V(-0.385, 0.384, 0.482);
    let notch = V(-0.312, 0.410, 0.489);
    c.trim(mesh, a - X * 0.017, b + X * 0.017, 0.011, TRIM, GOLD);
    c.triangle(mesh, [a, b, notch], Z, TEAL, CLOTH);
    c.triangle(mesh, [b, d, notch], Z, 0x3b8980, CLOTH);
    c.triangle(mesh, [a, notch, e], Z, 0x246364, CLOTH);
    c.face(
        mesh,
        [
            V(-0.333, 0.475, 0.488),
            V(-0.312, 0.494, 0.488),
            V(-0.288, 0.470, 0.492),
            V(-0.313, 0.453, 0.492),
        ],
        Z,
        0xe8c883,
        CLOTH,
    );
}

fn right_gable(mesh: &mut Mesh, c: Cabin) {
    for z in [-0.227, 0.216] {
        window(mesh, c, V(0.450, 0.391, z), [Z, X], [0.107, 0.087]);
    }
    let z = 0.167;
    c.box_at(
        mesh,
        V(0.373, 0.716, z),
        V(0.208, 0.109, 0.261),
        0x9e6043,
        WOOD,
    );
    c.triangle(
        mesh,
        [
            V(0.479, 0.761, z - 0.131),
            V(0.479, 0.761, z + 0.131),
            V(0.479, 0.841, z),
        ],
        X,
        0xbf8558,
        WOOD,
    );
    for sign in [-1., 1.] {
        shingles(mesh, c, 3, 4, if sign > 0. { 901 } else { 983 }, |t, u| {
            V(0.341 + 0.313 * u, 0.852 - 0.092 * t, z + sign * 0.157 * t)
        });
        c.trim(
            mesh,
            V(0.484, 0.771, z + sign * 0.144),
            V(0.484, 0.855, z),
            0.013,
            DARK,
            WOOD,
        );
    }
    panel(
        mesh,
        c,
        V(0.483, 0.780, z),
        [Z, X],
        [0.044, 0.022],
        DARK,
        WOOD,
    );
    panel(
        mesh,
        c,
        V(0.489, 0.780, z),
        [Z, X],
        [0.029, 0.011],
        0xe8ac63,
        GLOW,
    );
    c.trim(
        mesh,
        V(0.486, 0.749, z - 0.095),
        V(0.486, 0.749, z + 0.095),
        0.010,
        TRIM,
        WOOD,
    );
}

fn chimney(mesh: &mut Mesh, c: Cabin) {
    let x = -0.223;
    let z = -0.205;
    c.box_at(
        mesh,
        V(x, 0.849, z),
        V(0.183, 0.191, 0.159),
        0x686560,
        STONE,
    );
    for i in 0..5 {
        let y = 0.806 + 0.027 * i as f32;
        c.box_at(
            mesh,
            V(x, y, z),
            V(0.196, 0.023, 0.172),
            tint(&MASONRY, i + 130),
            STONE,
        );
        let dx = if i % 2 == 0 { -0.025 } else { 0.029 };
        c.box_at(
            mesh,
            V(x + dx, y, z + 0.086),
            V(0.008, 0.022, 0.005),
            0x4e4f4b,
            STONE,
        );
    }
    c.box_at(
        mesh,
        V(x, 0.950, z),
        V(0.219, 0.027, 0.195),
        MASONRY[3],
        STONE,
    );
    c.box_at(
        mesh,
        V(x, 0.968, z),
        V(0.098, 0.011, 0.098),
        0x303431,
        STONE,
    );
}

const BARK: [u32; 7] = [
    0x4d3128, 0x69412f, 0x75492f, 0x815339, 0x996141, 0x5b3d31, 0x8a5835,
];
const NEEDLES: [u32; 8] = [
    0x21453c, 0x2d5245, 0x375d45, 0x457050, 0x54794d, 0x628455, 0x7a925d, 0x4e6e43,
];
const RING: usize = 10;

fn radial(angle: f32) -> V {
    V(angle.cos(), 0., angle.sin())
}

fn crown_point(p: V, base: V, max_radius: f32) -> V {
    let d = p - base;
    let length = d.0.hypot(d.2);
    if length > max_radius {
        let keep = max_radius / length;
        base + V(d.0 * keep, d.1, d.2 * keep)
    } else {
        p
    }
}

fn fir_centre(base: V, height: f32, reach: f32, t: f32) -> V {
    base + V(
        reach * (0.062 * t + 0.026 * (t * TAU).sin()),
        height * t,
        reach * (-0.052 * t + 0.017 * (t * 3.7).sin()),
    )
}

fn bark_strip(mesh: &mut Mesh, a: &[V; RING], b: &[V; RING], axis: V, row: usize) {
    let seed = if axis == Y {
        row as u32 * 13
    } else {
        79 + row as u32 * 19
    };
    for i in 0..RING {
        let j = (i + 1) % RING;
        let midpoint = (a[i] + a[j]) * 0.5;
        let out = midpoint - a[0].blend(a[RING / 2], 0.5);
        let out = out - axis * out.dot(axis);
        let colour = tint(&BARK, seed + i as u32);
        #[cfg(feature = "cooked-materials")]
        let colour = crate::materials::tint(colour, crate::materials::bark(i, row));
        mesh.quad([a[i], a[j], b[j], b[i]], out, colour, WOOD);
    }
}

fn knot(mesh: &mut Mesh, centre: V, angle: f32, radius: f32) {
    let out = radial(angle);
    let side = Y.cross(out);
    for ring in 0..3 {
        let inner = [0., 0.42, 0.72][ring];
        let outer = [0.42, 0.72, 1.][ring];
        let colour = [0x382925, 0xaa7548, 0x58392b][ring];
        let sample = |i: usize, scale: f32| {
            let a = TAU * i as f32 / 8.;
            centre
                + (side * a.cos() + Y * (a.sin() * 1.6)) * (radius * scale)
                + out * (radius * 0.14 * (1. - scale))
        };
        for i in 0..8 {
            let [a, b] = [sample(i, outer), sample(i + 1, outer)];
            let d = sample(i + 1, inner);
            if inner == 0. {
                mesh.tri([a, b, d], out, colour, WOOD);
            } else {
                mesh.quad([a, b, d, sample(i, inner)], out, colour, WOOD);
            }
        }
    }
}

fn needle_fan(mesh: &mut Mesh, from: V, to: V, width: f32, envelope: (V, f32), seed: u32) {
    let forward = to - from;
    let side = Y.cross(forward).unit();
    let (base, max_radius) = envelope;
    let point = |i: usize, flank: f32| {
        let t = [0., 0.21, 0.43, 0.66, 0.85, 1.][i];
        let fan = [0.16, 1., 0.72, 0.64, 0.32, 0.038][i];
        let lift = [0., 0.21, 0.24, 0.18, 0.09, 0.][i];
        let bias = 1. - flank * (0.08 + noise(seed + i as u32 * 17) * 0.14);
        let p = from
            + forward * t
            + side * (width * fan * flank * bias)
            + Y * (width * (lift - flank.abs() * fan * 0.29));
        crown_point(p, base, max_radius)
    };
    for i in 0..5 {
        let index = seed + i as u32 * 13;
        let shade = tint(&NEEDLES[..6], index);
        let top = tint(&NEEDLES[3..], index + 919);
        let a = point(i, 0.);
        let b = point(i + 1, 0.);
        mesh.quad([a, b, point(i + 1, -1.), point(i, -1.)], Y, shade, PLANT);
        mesh.quad([a, point(i, 1.), point(i + 1, 1.), b], Y, top, PLANT);
    }
}

pub fn roots(mesh: &mut Mesh, base: V, size: V, cut: bool) {
    let height = size.1;
    let reach = (height * 0.18).min(0.76);
    let trunk = (size.0.min(size.2) * 0.46).min(height * 0.11).min(0.30);
    for i in 0..6 {
        let out = radial(TAU * i as f32 / 6. + 0.31);
        let root = crown_point(base + out * (trunk * (1.72 + noise(i) * 0.67)), base, reach);
        let foot = crown_point(base + out * (trunk * 0.57), base, reach);
        mesh.taper(
            foot + Y * if cut {
                (height * 0.062).min(0.079)
            } else {
                height * 0.062
            },
            root + Y * (trunk * 0.16),
            [trunk * 0.34, trunk * 0.12],
            5,
            tint(&BARK, i + 81),
            WOOD,
        );
    }
}

pub fn tree(mesh: &mut Mesh, base: V, size: V, cut: bool) {
    if !valid(base, size) {
        return;
    }
    let height = size.1;
    let reach = (height * 0.18).min(0.76);
    let trunk = (size.0.min(size.2) * 0.46).min(height * 0.11).min(0.30);
    let levels = [
        0.,
        0.16_f32.min(height * 0.11) / height,
        0.16,
        0.36,
        0.57,
        0.72,
        0.85,
        0.96,
        1.,
    ];
    let radii = [1.42, 1.09, 0.87, 0.74, 0.58, 0.43, 0.28, 0.10, 0.024];
    let ring = |n: usize| {
        let centre = fir_centre(base, height, reach, levels[n]);
        std::array::from_fn(|i| {
            let a = TAU * i as f32 / RING as f32 + n as f32 * 0.025;
            let bias = 0.91 + 0.18 * noise(i as u32 * 101 + 53);
            centre + radial(a) * (radii[n] * trunk * bias)
        })
    };
    if cut {
        let bottom = ring(1);
        let centre = fir_centre(base, height, reach, levels[1]);
        for i in 0..RING {
            mesh.tri(
                [bottom[i], bottom[(i + 1) % RING], centre],
                -Y,
                0xefb576,
                WOOD,
            );
        }
    } else {
        roots(mesh, base, size, false);
    }
    for i in usize::from(cut)..levels.len() - 1 {
        bark_strip(mesh, &ring(i), &ring(i + 1), Y, i);
    }
    for (t, angle, width) in [(0.18, 0.71, 0.27), (0.284, 1.48, 0.31), (0.357, 0.11, 0.24)] {
        let out = radial(angle);
        let centre = fir_centre(base, height, reach, t) + out * (trunk * (0.99 - t * 0.65));
        knot(mesh, centre, angle, trunk * width);
    }

    // Offset successive whorls so the crown does not read as stacked cones.
    for (tier, (t, radius, count)) in [
        (0.433, 0.98, 7),
        (0.503, 0.94, 7),
        (0.583, 0.84, 6),
        (0.676, 0.72, 6),
        (0.753, 0.66, 6),
        (0.808, 0.52, 6),
        (0.855, 0.44, 5),
        (0.894, 0.33, 5),
        (0.932, 0.24, 5),
        (0.975, 0.137, 4),
    ]
    .into_iter()
    .enumerate()
    {
        let leader = fir_centre(base, height, reach, t);
        for i in 0..count {
            let seed = tier as u32 * 101 + i * 37 + 91;
            let a = TAU * i as f32 / count as f32 + tier as f32 * 0.514 + 0.17 * noise(seed);
            let out = radial(a);
            let branch_length = reach * radius * (0.83 + 0.17 * noise(seed + 97));
            let origin = leader + Y * (height * 0.016 * (noise(seed + 31) - 0.5));
            let tip = origin + out * branch_length + Y * (height * (-0.013 + 0.034 * t));
            let centre = origin.blend(tip, 0.52) - Y * (height * 0.016);
            let stem = trunk * (0.20 - 0.13 * t);
            mesh.taper(origin, centre, [stem, stem * 0.48], 4, 0x704f32, WOOD);
            needle_fan(
                mesh,
                origin + out * (branch_length * 0.16),
                tip,
                branch_length * 0.24,
                (base, reach),
                seed + 413,
            );
            for hand in [-1., 1.] {
                let fork = radial(a + hand * (0.55 + 0.23 * noise(seed + 315)));
                let end = centre
                    + fork * (branch_length * 0.47)
                    + Y * (height * (0.011 + 0.014 * noise(seed + 421)));
                needle_fan(
                    mesh,
                    origin.blend(centre, 0.75),
                    end,
                    branch_length * 0.16,
                    (base, reach),
                    seed + if hand > 0. { 797 } else { 569 },
                );
            }
        }
    }
}

fn fractured_cap(mesh: &mut Mesh, rim: &[V; RING], centre: V, out: V, radius: f32) {
    let radii = [1., 0.86, 0.78, 0.69, 0.61, 0.54, 0.43, 0.33, 0.24, 0.13, 0.];
    let colors = [
        0x97643c, 0xe2ac62, 0xbe8347, 0xe8b66e, 0xbd834c, 0xd4a167, 0xad7441, 0xc89456, 0x9c673b,
        0xb8834b,
    ];
    for (j, pair) in radii.windows(2).enumerate() {
        for i in 0..RING {
            let next = (i + 1) % RING;
            let a = centre.blend(rim[i], pair[0]);
            let b = centre.blend(rim[next], pair[0]);
            let d = centre.blend(rim[next], pair[1]);
            if pair[1] == 0. {
                mesh.tri([a, b, d], out, colors[j], WOOD);
            } else {
                mesh.quad(
                    [a, b, d, centre.blend(rim[i], pair[1])],
                    out,
                    colors[j],
                    WOOD,
                );
            }
        }
    }
    let lift = out * (radius * 0.014);
    for (i, inside) in [(1, 0.20), (4, 0.50), (7, 0.34)] {
        let next = (i + 1) % RING;
        let edge = rim[i].blend(rim[next], 0.24);
        let lip = rim[i].blend(rim[next], 0.34);
        let mid = centre.blend(edge, inside);
        mesh.tri([edge + lift, lip + lift, mid + lift], out, 0x603a25, WOOD);
    }
    for i in [1, 4, 6] {
        let next = (i + 1) % RING;
        let p = rim[i];
        let q = p.blend(rim[next], 0.68);
        let tip = p.blend(q, 0.34) + out * (radius * (0.29 + 0.16 * noise(i as u32 + 37)));
        mesh.tri([p, q, tip], out + Y, 0xe7b271, WOOD);
        mesh.tri([centre.blend(p, 0.78), p, tip], out, 0xad7847, WOOD);
    }
}

pub fn log(mesh: &mut Mesh, base: V, size: V) {
    if !valid(base, size) {
        return;
    }
    let (axis, length, breadth) = if size.0 > size.2 {
        (X, size.0, size.2)
    } else {
        (Z, size.2, size.0)
    };
    let across = Y.cross(axis);
    let diameter = breadth
        .max(size.1 * 0.18)
        .min(length * 0.31)
        .min(size.1 * 0.73);
    let radius = diameter * 0.5;
    let height = radius.min(size.1 * 0.38);
    let end = 0.5 - radius * 0.63 / length;
    let levels = [-end, -0.377, -0.201, 0.047, 0.251, 0.392, end];
    let width = [1.02, 1.09, 0.98, 0.90, 0.82, 0.76, 0.72];
    let centre = |i: usize| {
        base + axis * (length * levels[i])
            + across * (radius * 0.19 * (i as f32 * 0.83).sin())
            + Y * (height * (0.06 + width[i]))
    };
    let ring = |row: usize| -> [V; RING] {
        let seed = row as u32 * 19;
        std::array::from_fn(|i| {
            let a = TAU * i as f32 / RING as f32 + row as f32 * 0.023;
            let bias = 0.95 + 0.10 * noise(i as u32 * 13 + seed);
            let torn = if row == 0 || row == levels.len() - 1 {
                radius * 0.28 * (noise(i as u32 * 71 + seed) - 0.5)
            } else {
                0.
            };
            centre(row)
                + across * (radius * width[row] * bias * a.cos())
                + Y * (height * width[row] * bias * a.sin())
                + axis * torn
        })
    };
    for i in 0..levels.len() - 1 {
        bark_strip(mesh, &ring(i), &ring(i + 1), axis, i);
    }
    let last = levels.len() - 1;
    fractured_cap(
        mesh,
        &ring(0),
        centre(0) - axis * (radius * 0.12),
        -axis,
        radius,
    );
    fractured_cap(
        mesh,
        &ring(last),
        centre(last) + axis * (radius * 0.17),
        axis,
        radius,
    );

    for (t, sign, cant, rise) in [
        (-0.29, -1., -0.054, 1.7),
        (-0.13, 1., 0.091, 1.1),
        (0.12, -1., 0.076, 1.3),
        (0.32, 1., -0.034, 0.91),
    ] {
        let root =
            base + axis * (length * t) + across * (sign * radius * 0.40) + Y * (height * 1.45);
        let direction = (across * sign + Y * rise + axis * (cant * 4.)).unit();
        let tip = root + direction * radius * (1.4 + rise * 0.3);
        let stub = radius * (0.29 + rise * 0.045);
        mesh.taper(root, tip, [stub, stub * 0.60], 5, BARK[2], WOOD);
        mesh.taper(
            tip,
            tip + direction * (stub * 0.16),
            [stub * 0.60, stub * 0.49],
            5,
            0xc68e51,
            WOOD,
        );
    }
}
