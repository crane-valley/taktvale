//! World-space curls of ochre dust with short ballistic grains.
use super::{Landing, Lens, Mesh, V, Volume, Y};
use std::f32::consts::TAU;
use taktvale_bellback::{
    math::X,
    mesh::{Noise, PATH},
};

pub(super) const LIFE: u32 = 26;

struct Puff {
    center: V,
    width: f32,
    height: f32,
    tint: V,
    opacity: f32,
    phase: f32,
}

pub(super) fn paint(
    mesh: &mut Mesh,
    wind: &Volume,
    landings: impl Iterator<Item = Landing>,
    amount: f32,
    lens: Lens,
) -> Vec<u8> {
    let mut puffs = Vec::new();
    for landing in landings {
        emit(mesh, wind, landing, amount, &mut puffs);
    }
    let depth = |p: &Puff| lens.forward.dot(p.center - lens.eye);
    puffs.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    let mut stream = Mesh::default();
    stream.data.reserve(puffs.len() * 6 * 40);
    for puff in puffs {
        for (x, y) in [
            (-1., -1.),
            (-1., 1.),
            (1., -1.),
            (1., -1.),
            (-1., 1.),
            (1., 1.),
        ] {
            let p = puff.center + lens.right * (puff.width * x) + lens.up * (puff.height * y);
            stream.vertex(p, V(x, y, puff.phase), puff.tint, puff.opacity);
        }
    }
    stream.data
}

fn emit(mesh: &mut Mesh, wind: &Volume, landing: Landing, amount: f32, puffs: &mut Vec<Puff>) {
    let mut rng = Noise::seed(0x4aff_327b ^ landing.seed);
    let t = landing.age as f32;
    let weight = landing.strength * amount;
    let drift = wind.velocity(landing.at + Y * 0.18);
    let drift = V(drift.0, 0., drift.2);
    let angle = rng.between(0., TAU);
    for i in 0..13 {
        let radial = X.offset(angle + (i as f32 + rng.between(-0.31, 0.31)) * TAU / 13.);
        let sweep = radial.cross(Y);
        let life = rng.between(16., LIFE as f32);
        let u = (t + 0.5) / life;
        let travel = rng.between(0.49, 1.05);
        let height = rng.between(0.18, 0.44);
        let roll = rng.between(-0.17, 0.17);
        let radius = rng.between(0.22, 0.42);
        let tint = V::rgb(rng.choice(&[0xffdfac, 0xeec789, 0xe6b17a, 0xffdeb6]));
        let phase = rng.between(0., 37.);
        if u >= 1. {
            continue;
        }
        let spread = 1. - (1. - u).powi(3);
        let size = weight * radius * (0.37 + 0.63 * spread);
        let center = landing.at
            + radial * (0.12 + travel * weight * spread)
            + sweep * (roll * u)
            + drift * (0.13 * weight * u * u)
            + Y * (0.035 + height * u * weight);
        let opacity = weight * (1. - u * u).powi(2);
        puffs.push(Puff {
            center,
            width: size * 1.34,
            height: size * 0.64,
            tint,
            opacity: opacity * 0.72,
            phase: phase + u * 0.83,
        });
        puffs.push(Puff {
            center: center + (sweep * 0.54 + Y * 0.24 - radial * 0.31) * size,
            width: size * 0.8,
            height: size * 0.73,
            tint,
            opacity: opacity * 0.46,
            phase: phase + 3.21 - u,
        });
    }
    for i in 0..22 {
        let out = X.offset(i as f32 * 2.3999631 + angle);
        let speed = rng.between(1.8, 4.6);
        let up = rng.between(1.15, 3.3);
        let radius = rng.between(0.009, 0.029);
        let colour = rng.choice(&[0xffe6ab, 0xdfa35c, 0xb37842]);
        let seconds = (t + 0.5) / 60.;
        let rise = seconds * (up - 10. * seconds);
        if rise <= 0. {
            continue;
        }
        let r = radius * weight * (1. - 10. * seconds / up);
        let center =
            landing.at + out * (0.12 + weight * seconds * speed) + Y * (0.018 + weight * rise);
        mesh.box_axes(
            center,
            out * (2.9 * r),
            Y * (1.35 * r),
            out.cross(Y) * (1.85 * r),
            colour,
            PATH,
        );
    }
}
