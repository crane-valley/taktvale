#[path = "props/details.rs"]
mod details;
use super::*;
use crate::{
    actors::{self, Walker},
    grove,
};
use std::f32::consts::TAU;

pub const COLORS: [u32; 4] = [0xd84921, 0x207aa6, 0x2f9661, 0x8846b7];

fn fruit(m: &mut Mesh, p: V, node: &Node) {
    let mut rng = Noise::seed(node.source.id);
    let trunk = p + Y * 0.45;
    m.taper(p - Y * 0.05, trunk, [0.049, 0.034], 6, 0x74412a, WOOD);
    for i in 0..10 {
        let outward = Z.offset(i as f32 * 2.4);
        let tip = trunk + outward * rng.between(0.12, 0.32) + Y * rng.between(-0.14, 0.27);
        m.taper(p + Y * 0.2, tip, [0.026, 0.012], 5, 0x6a3626, WOOD);
        for j in 0..7 {
            let d = outward.offset(j as f32 * 0.896);
            let len = rng.between(0.112, 0.216);
            let leaf = (d + Y * rng.between(0.04, 0.96)) * len;
            let side = d.cross(Y) * rng.between(0.031, 0.061);
            let dark = V::rgb(0x204632);
            let bright = V::rgb(rng.choice(&[0x79bc51, 0x9bbc33, 0xc6ce38, 0x78b92b]));
            let root = tip - d * 0.021;
            let middle = root + leaf * 0.51 + Y * 0.012;
            for sign in [-1., 1.] {
                let edge = middle + side * sign - Y * 0.022;
                let n = (Y + side * sign * 5.8).unit();
                for (v, c) in [
                    (root, dark),
                    (edge, dark.blend(bright, 0.42)),
                    (middle, bright * 0.81),
                    (middle, bright * 0.81),
                    (edge, dark.blend(bright, 0.42)),
                    (root + leaf, bright),
                ] {
                    m.vertex(v, n, c, 11.);
                }
            }
        }
        if i < node.remaining {
            let q = tip - Y * 0.079;
            m.rod(tip, q, 0.006, 0x774029, WOOD);
            details::apple(
                m,
                q,
                if i % 3 == 0 { 0xff9932 } else { 0xfa3326 },
                rng.between(0.063, 0.085),
            );
        }
    }
}

fn stone(m: &mut Mesh, p: V, qty: u8) {
    for i in 0..=qty.min(5) {
        let d = X.offset(f32::from(i) * 2.4);
        let size = if i == 0 {
            0.114
        } else {
            0.135 + 0.044 * (i % 3) as f32
        };
        let q = p + if i == 0 {
            V::default()
        } else {
            d * 0.182 + Y * 0.038
        };
        let tint = [0x667691, 0x837895, 0x9ba1ba, 0x96a5b5][usize::from(i) % 4];
        m.stone(q, V(size, size * 1.04, size * 0.84), 5, tint, STONE);
        if i > 0 {
            let u = q + Y * size;
            m.taper(
                u - Y * 0.075,
                u + Y * 0.088 + d * 0.061,
                [0.046, 0.024],
                5,
                0x6bd5d4,
                21.,
            );
            m.taper(
                u + Y * 0.088 + d * 0.061,
                u + Y * 0.121 + d * 0.074,
                [0.024, 0.],
                5,
                0xcef8e1,
                GOLD,
            );
        }
    }
}

fn timber(m: &mut Mesh, p: V, qty: u8) {
    let trunk = p - X * 0.11 - Z * 0.052;
    let stump = trunk + Y * 0.257;
    m.taper(trunk - Y * 0.049, stump, [0.234, 0.187], 9, 0x644034, WOOD);
    m.taper(stump, stump + Y * 0.019, [0.172, 0.17], 9, 0xf6bc6f, WOOD);
    for i in 0..4 {
        let d = X.offset(i as f32 * 1.57);
        m.taper(
            trunk + d * 0.24,
            stump - Y * 0.051 + d * 0.122,
            [0.078, 0.054],
            5,
            0x68392a,
            WOOD,
        );
    }
    for i in 0..qty.min(6) {
        let q = p
            + X * 0.212
            + Z * (f32::from(i % 3) - 1.) * 0.128
            + Y * (0.072 + f32::from(i / 3) * 0.14);
        let b = q + X * (0.18 + 0.022 * f32::from(i % 2));
        m.taper(q - X * 0.17, b, [0.072, 0.066], 8, 0x814126, WOOD);
        m.taper(b, b + X * 0.008, [0.058, 0.051], 8, 0xf6bd6f, WOOD);
    }
}

fn hearth(m: &mut Mesh, p: V) {
    for i in 0..10 {
        let d = Z.offset(i as f32 * TAU * 0.1);
        m.stone(
            p + d * 0.292 + Y * 0.054,
            V(0.117, 0.089, 0.111),
            5,
            if i % 2 == 0 { 0x6b706e } else { 0x55536a },
            STONE,
        );
    }
    m.taper(p, p + Y * 0.084, [0.24, 0.21], 10, 0xfa5918, GLOW);
    for k in [-1., 1.] {
        let root = p + X * 0.296 * k + Y * 0.055;
        m.rod(root, p + X * k * 0.261 + Y * 0.68, 0.026, 0x4f2d1b, WOOD);
        m.rod(
            root,
            p - X * k * 0.163 + Y * 0.145 + Z * k * 0.147,
            0.064,
            0x56271d,
            WOOD,
        );
    }
    m.rod(
        p - X * 0.363 + Y * 0.61,
        p + X * 0.363 + Y * 0.61,
        0.026,
        0x502b25,
        WOOD,
    );
    m.rod(p + Y * 0.605, p + Y * 0.44, 0.01, 0x22202c, 6.);
    m.stone(p + Y * 0.414, V(0.156, 0.111, 0.157), 8, 0x292533, 6.);
    m.taper(
        p + Y * 0.456,
        p + Y * 0.487,
        [0.164, 0.169],
        12,
        0xc39151,
        GOLD,
    );
    m.taper(
        p + Y * 0.487,
        p + Y * 0.49,
        [0.137, 0.135],
        12,
        0xe66223,
        STONE,
    );
}

fn flames(m: &mut Mesh, p: V, t: f32) {
    let top = p + Y * 0.16;
    m.firelight(
        top + Y * 0.189,
        3.1,
        0xff681a,
        5.1 + 0.55 * (t * 12.).sin() + 0.41 * (t * 4.7).cos(),
        0.176,
    );
    for i in 0..11 {
        let a = i as f32 * 2.4;
        let d = X.offset(a);
        let h = 0.069 + 0.169 * (t * 4. + a).sin().abs();
        let start = top + d * 0.128 - Y * 0.065;
        let end = start + Y * h + d * 0.031 + X * (t * 6.73 + a).cos() * 0.055;
        m.taper(
            start,
            end,
            [0.051, 0.004],
            5,
            if i % 3 == 0 { 0xffad29 } else { 0xfa5210 },
            GLOW,
        );
        let v = (t * 0.59 + 0.233 * i as f32).fract();
        let spark = start + d * 0.121 + Y * v * 0.79 + X * (0.11 * v + 0.024 * (t * 3.1 + a).sin());
        m.tri(
            [spark - X * 0.008, spark + X * 0.008, spark + Y * 0.026],
            Z,
            0xff8c15,
            GLOW,
        );
    }
}

fn store(m: &mut Mesh, p: V, b: &Building) {
    let iron = 0x354151;
    m.block(p + Y * 0.232, V(0.716, 0.435, 0.521), 0x623224, WOOD);
    for i in 0..4 {
        m.block(
            p + Y * (0.109 + i as f32 * 0.105),
            V(0.745, 0.094, 0.566),
            if i % 2 == 1 { 0x9a4923 } else { 0xb5672d },
            WOOD,
        );
    }
    for side in [-1., 1.] {
        m.block(
            p + X * 0.246 * side + Y * 0.254,
            V(0.085, 0.504, 0.589),
            iron,
            GOLD,
        );
        m.block(
            p + X * 0.364 * side + Y * 0.278,
            V(0.061, 0.083, 0.622),
            iron,
            GOLD,
        );
        m.block(
            p + Z * 0.291 * side + Y * 0.325,
            V(0.143, 0.156, 0.042),
            0xf3b443,
            GOLD,
        );
        m.stone(
            p + Z * 0.323 * side + Y * 0.314,
            V(0.033, 0.053, 0.025),
            5,
            iron,
            STONE,
        );
    }
    m.block(p + Y * 0.481, V(0.775, 0.055, 0.593), 0xd79041, WOOD);
    details::coffer(m, p);
    let total = weight(b.stock);
    if total > 0 {
        m.block(p + Y * 0.532, V(0.678, 0.046, 0.496), 0x47c19c, 18.);
        for i in 0..total.min(5) {
            let q = p + Y * 0.587 + X * (i as f32 - 2.) * 0.124;
            m.stone(q, V(0.061, 0.066, 0.07), 6, 0xffcd5c, GOLD);
        }
    }
}

fn cabin(m: &mut Mesh, p: V, variant: u32) {
    details::cottage(m, p, variant);
    let cedar = 0x78412b;
    let dark = 0x46242b;
    let gold = 0xe6a340;
    m.block(p + Y * 0.063, V(1.29, 0.219, 1.07), 0x5f5761, STONE);
    m.block(p + Y * 0.569, V(1.139, 0.83, 0.986), 0xffcc88, STONE);
    m.block(p + Y * 0.188, V(1.313, 0.102, 1.16), cedar, WOOD);
    for i in [-1., 1.] {
        for j in [-1., 1.] {
            m.block(
                p + Y * 0.603 + X * i * 0.54 + Z * j * 0.467,
                V(0.104, 0.821, 0.136),
                cedar,
                WOOD,
            );
        }
        let front = p + Z * i * 0.51;
        let a = front - X * 0.585 + Y * 0.921;
        let b = front + X * 0.585 + Y * 0.921;
        let top = front + Y * 1.51;
        m.tri([a, b, top], Z * i, 0xe2a865, WOOD);
        m.rod(a, b, 0.069, dark, WOOD);
        m.rod(front + Y * 0.977, top, 0.045, cedar, WOOD);
        let window = p + X * 0.576 * i + Y * 0.617;
        m.block(window, V(0.054, 0.44, 0.631), dark, WOOD);
        for k in [-1., 1.] {
            for l in [-1., 1.] {
                m.block(
                    window + Z * l * 0.128 + X * i * 0.036 + Y * k * 0.088,
                    V(0.021, 0.139, 0.214),
                    0xffaf47,
                    18.,
                );
            }
        }
        m.block(
            window - Y * 0.238 + X * i * 0.071,
            V(0.177, 0.061, 0.702),
            cedar,
            WOOD,
        );
        let slope = (Y + X * i).unit();
        let up = (Y - X * i).unit();
        for row in 0..6 {
            let q = p - X * i * 0.701 + Y * 0.876 + slope * row as f32 * 0.183;
            m.box_axes(q, Z * 1.37, slope * 0.25, up * 0.084, 0x233440, WOOD);
            for col in 0..9 {
                let w = q + Z * (col as f32 - 4.) * 0.156 + up * 0.058;
                let tint = [
                    [0x2e695e, 0x22666b, 0x1b555d],
                    [0x9e452a, 0x9d532e, 0x913e21],
                    [0x2c557c, 0x2a4c68, 0x314762],
                    [0x633854, 0x722f39, 0x662b33],
                ][variant as usize % 4][(col + row) % 3];
                m.box_axes(w, Z * 0.15, slope * 0.21, up * 0.044, tint, WOOD);
            }
        }
        for sign in [-1., 1.] {
            let q = p + Z * sign * 0.687;
            m.rod(
                q + Y * 0.786 - X * i * 0.789,
                q + Y * 1.589,
                0.056,
                cedar,
                WOOD,
            );
            m.rod(
                q + Y * 0.783 - X * i * 0.794,
                q + Y * 0.788 - X * i * 0.834,
                0.065,
                gold,
                GOLD,
            );
        }
    }
    let peak = p + Y * 1.591;
    m.rod(peak - Z * 0.808, peak + Z * 0.808, 0.062, dark, WOOD);
    let door = p + Z * 0.513 + Y * 0.531;
    m.block(door, V(0.499, 0.703, 0.053), dark, WOOD);
    for i in -2..3 {
        m.block(
            door + X * i as f32 * 0.077 + Z * 0.053,
            V(0.069, 0.62, 0.05),
            0x983b22,
            WOOD,
        );
    }
    m.stone(
        door + Z * 0.093 + X * 0.121,
        V(0.04, 0.042, 0.042),
        6,
        gold,
        GOLD,
    );
    let lamp = p + Y * 0.76 + Z * 0.637 - X * 0.371;
    m.rod(lamp + Y * 0.13, lamp + Y * 0.217, 0.017, cedar, WOOD);
    m.stone(lamp, V(0.093, 0.141, 0.091), 8, 0xffab4d, 18.);
    m.taper(
        lamp + Y * 0.11,
        lamp + Y * 0.184,
        [0.135, 0.048],
        6,
        dark,
        WOOD,
    );
    m.light(lamp + Z * 0.106, 1.9, 0xffa560, 2.76);
    let flue = p + X * 0.37 - Z * 0.289 + Y * 1.344;
    m.block(flue, V(0.199, 0.626, 0.213), 0x733027, STONE);
    m.block(flue + Y * 0.269, V(0.26, 0.092, 0.279), dark, STONE);
}

pub struct Lots {
    pub data: std::sync::Arc<Vec<u8>>,
    lights: Vec<crate::lighting::Lamp>,
}

pub fn lots(c: &Camp) -> Lots {
    let mut m = Mesh::default();
    for n in c.nodes() {
        let p = alder::position(n.source.at);
        match n.source.item {
            Item::Fruit => fruit(&mut m, p, n),
            Item::Stone => stone(&mut m, p, n.remaining),
            Item::Timber => timber(&mut m, p, n.remaining),
            _ => unreachable!(),
        }
    }
    for b in c.buildings() {
        let p = alder::position(b.at);
        match b.kind {
            Structure::Storehouse => store(&mut m, p, b),
            Structure::Cabin => cabin(&mut m, p, b.id),
            Structure::Hearth => hearth(&mut m, p),
        }
    }
    details::bunting(&mut m, c.buildings());
    Lots {
        data: std::sync::Arc::new(m.data),
        lights: m.lights,
    }
}

fn gatherer(m: &mut Mesh, walker: &Walker, axe: bool) {
    let p = walker.feet;
    let mut model = Mesh::default();
    actors::traveller(&mut model, walker);
    for mut part in model.draws {
        if part.name() == "grip" || part.name() == "sabre" {
            continue;
        }
        part.resize_about(p, 0.49);
        if part.name() == "tunic" {
            let point = |x, y, z| part.point(V(x, y, z));
            let top = point(0., 0.25, 0.57);
            let end = point(0., -0.04, 0.54);
            m.taper(end, top, [0.104, 0.12], 8, 0x7d3726, WOOD);
            m.stone(top, V(0.127, 0.057, 0.121), 7, 0xdf8e45, WOOD);
            for t in [0.05, 0.33, 0.98] {
                let base = end.blend(top, t);
                m.taper(base, base + Y * 0.017, [0.128, 0.128], 8, 0xf5b34c, GOLD);
            }
        }
        if axe && part.name() == "glove" {
            let u = X.offset(walker.yaw);
            let v = (-Z).offset(walker.yaw);
            let right = (part.point(V::default()) - p).dot(u) > 0.;
            if right {
                let grip = part.point(V::default());
                let end = grip + v * 0.241 + Y * (0.131 + walker.swing * 0.19);
                details::hatchet(m, grip, end, u);
            }
        }
        m.draws.push(part);
    }
    m.feet.push((p, 0.289));
}

pub fn compose(g: &Village, mode: Mode, markers: bool) -> Mesh {
    let mut m = Mesh {
        retained: Some(g.props.data.clone()),
        ..Mesh::default()
    };
    let time = g.seconds();
    mill::sails(&mut m, alder::hub(), time);
    for b in g.world.buildings() {
        if b.kind == Structure::Hearth {
            flames(&mut m, alder::position(b.at), time);
        }
    }
    m.lights.extend_from_slice(&g.props.lights);
    let focus = g.focus();
    m.lights
        .sort_by(|a, b| (a.at - focus).length().total_cmp(&(b.at - focus).length()));
    for (i, player) in g.world.players().iter().enumerate() {
        let feet = g.actor(i);
        let anim = g.poses[i];
        let walking = anim.walk > 0;
        let swing = (anim.work as f32 / 21. * std::f32::consts::PI)
            .sin()
            .max(0.);
        let pose = Walker {
            feet,
            time: time + i as f32 * 1.31,
            lower: swing * 0.14,
            yaw: anim.yaw,
            stride: if walking { time * 10. } else { 0. },
            air: false,
            cloak: COLORS[i],
            swing,
            blade_tip: None,
        };
        gatherer(&mut m, &pose, player.pack[Item::Axe as usize] != 0);
        if mode == Mode::Contact || markers && g.seat == i {
            m.halo(
                feet + Y * 0.021,
                X,
                Z,
                0.244,
                if i == g.seat { 0xffdf72 } else { 0xabead8 },
                WIRE,
            );
        }
    }
    if mode == Mode::Contact {
        let at = alder::position(g.player().at);
        m.halo(at + Y * 0.049, X, Z, 2., 0x66ffae, WIRE);
        for axis in [X, Z] {
            for j in -63..64 {
                let a = axis * j as f32;
                let b = a + axis;
                m.rod(
                    alder::on(a.0, a.2) + Y * 0.04,
                    alder::on(b.0, b.2) + Y * 0.04,
                    0.014,
                    0xffb555,
                    WIRE,
                );
            }
        }
    }
    m
}
