use crate::mesh::{GLOW, Mesh, STONE, WOOD};
use crate::vector::{V, X, Y, Z};
use std::f32::consts::TAU;

fn billet(mesh: &mut Mesh, p: V, angle: f32, half: f32, lift: f32) {
    let axis = Z.offset(angle);
    let side = X.offset(angle);
    let shape = [
        (-0.040, 0.),
        (0.036, 0.004),
        (0.043, 0.030),
        (0.013, 0.067),
        (-0.020, 0.059),
        (-0.047, 0.030),
    ];
    let a = shape.map(|(x, y)| p - axis * half + side * x + Y * y);
    let b = shape.map(|(x, y)| p + axis * (half + 0.008 * x / 0.045) + side * x + Y * (y + lift));
    let bark = [0x332321, 0x56372a, 0xbb7844, 0xd99a54, 0xa8653b, 0x71452d];
    let caps = [0x896041, 0xb88351, 0xe7b574, 0xf0c98b, 0xc99359, 0xae7447];
    let a_mid = p - axis * half + Y * 0.027;
    let b_mid = p + axis * half + Y * (0.027 + lift);
    for (i, &c) in bark.iter().enumerate() {
        let j = (i + 1) % shape.len();
        let n = a[i] + a[j] - a_mid * 2.;
        mesh.quad([a[i], a[j], b[j], b[i]], n, c, WOOD);
        mesh.tri([a_mid, a[j], a[i]], -axis, caps[i], WOOD);
        mesh.tri([b_mid, b[i], b[j]], axis, caps[i], WOOD);
    }
}
fn lick(mesh: &mut Mesh, base: V, lean: V, w: f32, height: f32, spin: f32, core: bool) {
    let bands = [(0., 0.67), (0.21, 1.), (0.56, 0.66), (0.79, 0.36), (1., 0.)];
    let colors = if core {
        [0xf2671b, 0xffb42d, 0xffde65, 0xfff0a3]
    } else {
        [0xcf3212, 0xeb4b14, 0xff801c, 0xffbc39]
    };
    let point = |(t, rad): (f32, f32), a: f32| {
        base + Y * (height * t) + lean * (t * t) + Z.offset(a + t * 0.48) * (w * rad)
    };
    for (row, bands) in bands.windows(2).enumerate() {
        for i in 0..6 {
            let u = spin + TAU * i as f32 / 6.;
            let v = spin + TAU * (i + 1) as f32 / 6.;
            let a = point(bands[0], u);
            let b = point(bands[0], v);
            let c = point(bands[1], v);
            let out = Z.offset((u + v) * 0.5);
            if bands[1].1 == 0. {
                mesh.tri([a, b, c], out, colors[row], GLOW);
            } else {
                mesh.quad([a, b, c, point(bands[1], u)], out, colors[row], GLOW);
            }
        }
    }
}

#[cfg(test)]
pub fn draw(mesh: &mut Mesh, centre: V, tick: u32, lit: bool) {
    at(mesh, centre, tick as f32, lit, 0.);
}

pub fn at(mesh: &mut Mesh, centre: V, turn: f32, lit: bool, flare: f32) {
    let stones = [0x75726e, 0x927b68, 0x665e59, 0x8b8c87];
    for i in 0..9 {
        let f = i as f32;
        let a = TAU * f / 9. + 0.069 * (f * 3.8).sin();
        let r = 0.255 + 0.008 * (f * 4.9).cos();
        let y = 0.047 + 0.009 * (f * 2.2).sin();
        mesh.stone(
            centre + Z.offset(a) * r + Y * (y + 0.004),
            V(0.063, y, 0.066),
            5,
            stones[i % stones.len()],
            STONE,
        );
    }
    mesh.taper(
        centre + Y * 0.005,
        centre + Y * 0.019,
        [0.206, 0.211],
        12,
        0x403430,
        STONE,
    );
    billet(mesh, centre + V(-0.035, 0.023, 0.012), 0.94, 0.166, 0.026);
    billet(mesh, centre + V(0.042, 0.025, -0.031), -0.77, 0.159, 0.020);
    billet(mesh, centre + V(-0.013, 0.065, 0.030), 2.26, 0.141, 0.020);
    let time = turn / 14.;
    for i in 0..8 {
        let f = i as f32;
        let at = centre
            + Z.offset(f * 2.399) * (0.118 + 0.009 * f)
            + Y * (0.033 + 0.004 * (f * 2.).sin());
        let warm = lit && (f * 2.8 + time * 5.5).sin() > 0.21;
        let c = if warm {
            0xce481a
        } else if i % 3 == 0 {
            0x655752
        } else {
            0x302627
        };
        mesh.stone(
            at,
            V(0.027, 0.013, 0.021),
            4,
            c,
            if warm { GLOW } else { STONE },
        );
    }
    if !lit {
        return;
    }
    let breath = 0.95 + 0.095 * (time * 6.2).sin() + 0.43 * flare;
    for i in 0..5 {
        let f = i as f32;
        let angle = f * TAU / 4. + 0.22;
        let core = i == 4;
        let r = if core { 0.009 } else { 0.071 };
        let base = centre + Z.offset(angle) * r + Y * (0.091 + 0.014 * f.sin());
        let lean = Z.offset(angle + 0.65 * (time * 3.6 + f).sin())
            * (0.048 + 0.029 * (time * 7.4 + f).cos());
        let height = if core {
            0.37
        } else {
            0.211 + 0.044 * (time * 8.1 + f * 2.1).sin()
        };
        lick(
            mesh,
            base,
            lean,
            if core { 0.054 } else { 0.049 },
            height * breath,
            angle,
            core,
        );
    }
    for i in 0..13 {
        let f = i as f32;
        let age = (time * (0.71 + f * 0.051) + f * 0.367).fract();
        let axis = Z.offset(f * 2.399 + age * 0.9);
        let drift = V(0.15, 0., 0.06) * (age * age);
        let p =
            centre + drift + axis * (0.043 + 0.13 * age) + Y * (0.21 + (0.5 + 0.28 * flare) * age);
        let flux = (1. - age) * (0.005 + 0.005 * (f * 3.1).cos().abs());
        let c = if age < 0.49 { 0xffcd59 } else { 0xe86228 };
        for (u, v) in [(X, Z), (Z, -X), (-X, -Z), (-Z, X)] {
            mesh.tri(
                [p + u * flux, p + v * flux, p + Y * (flux * 2.7)],
                u + v,
                c,
                GLOW,
            );
            mesh.tri([p + u * flux, p - Y * flux, p + v * flux], u + v, c, GLOW);
        }
    }
}
