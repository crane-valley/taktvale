use super::{Frame, Mode, layout::Globals};
use crate::{
    look::Look,
    math::{Lens, V, Y, Z},
    mesh::Lamp,
};
use taktvale_client::kit::view::{Axes, Rows, cube_face};

const SUN_SPAN: f32 = 39.;
const SUN_DEPTH: f32 = 256.;
pub const FILLS: usize = 4;
const FEET: usize = 4;

pub struct Lit<'a> {
    pub size: [u32; 2],
    pub lamps: &'a [Lamp],
    pub casts: bool,
    pub air: V,
}

pub fn radiance(lamp: &Lamp) -> [f32; 3] {
    lamp.tint.array().map(|t| t * t * lamp.intensity)
}

fn row([x, y, z]: [f32; 3], w: f32) -> [f32; 4] {
    [x, y, z, w]
}

pub fn eye(lens: &Lens) -> Rows {
    let axes = Axes {
        at: lens.eye.array(),
        right: lens.right.array(),
        up: lens.up.array(),
        ahead: lens.forward.array(),
    };
    let slope = [lens.aspect / lens.focal, 1. / lens.focal];
    axes.perspective(slope, Lens::NEAR, Lens::FAR)
}

pub fn sun(look: Look, focus: V) -> Rows {
    let ahead = -look.sun();
    let right = ahead.cross(if ahead.1 < -0.985 { Z } else { Y }).unit();
    let up = right.cross(ahead);
    // Whole texels, or the edges of the shadows would crawl with the player.
    let texel = SUN_SPAN / look.shadow() as f32;
    let snap = |axis: V| axis * ((focus.dot(axis) / texel).round() * texel);
    let axes = Axes {
        at: (snap(right) + snap(up) + ahead * focus.dot(ahead)).array(),
        right: right.array(),
        up: up.array(),
        ahead: ahead.array(),
    };
    axes.parallel(SUN_SPAN, SUN_DEPTH)
}

pub fn face(lamp: &Lamp, face: usize) -> Rows {
    cube_face(lamp.at.array(), face, 1., lamp.radius / 48., lamp.radius)
}

pub fn globals(f: &Frame, lit: &Lit) -> Globals {
    let look = f.look;
    let [sunlight, sky, ground, mist] = look.palette();
    let [w, h] = lit.size.map(|v| v as f32);
    let side = look.shadow() as f32;
    let lamp = lit.lamps.first();
    let fills = lit.lamps.iter().skip(1).take(FILLS);
    let (mut fill_at, mut fill_light) = ([[0.; 4]; FILLS], [[0.; 4]; FILLS]);
    if look.fill {
        for (i, l) in fills.enumerate() {
            fill_at[i] = row(l.at.array(), l.radius.powi(-2));
            fill_light[i] = row(radiance(l), 0.)
        }
    }
    let mut feet = [[0.; 4]; FEET];
    let mut near: Vec<_> = f.moving.feet.iter().collect();
    let away = |(at, _): &(V, f32)| (*at - f.focus).length();
    near.sort_by(|a, b| away(a).total_cmp(&away(b)));
    for (to, (at, radius)) in feet.iter_mut().zip(near) {
        *to = row(at.array(), radius.powi(-2))
    }
    let texel = if lit.casts {
        1. / look.lamp_side() as f32
    } else {
        0.
    };
    Globals {
        clip: eye(&f.lens),
        sun_clip: sun(look, f.focus),
        eye_seconds: row(f.lens.eye.array(), f.seconds),
        sunward_offset: row(look.sun().array(), SUN_SPAN / side * 0.76),
        sunlight_bias: row(sunlight, 0.000024),
        sky: row(sky, 0.),
        ground: row(ground, 0.),
        mist_density: row(mist, 0.00089),
        size_sun_side: [w, h, side, 0.],
        air_origin: row(lit.air.array(), 0.),
        focus_cutaway: row((f.focus + Y * (0.484 * f.cutaway)).array(), f.cutaway),
        depth_only: [f32::from(u8::from(f.mode == Mode::Depth)), 0., 0., 0.],
        lamp_reach: lamp.map_or([0.; 4], |l| row(l.at.array(), l.radius)),
        lamp_light_texel: row(lamp.map_or([0.; 3], radiance), texel),
        lamp_falloff_spread: lamp.map_or([0.; 4], |l| [l.radius.powi(-2), l.spread, 0., 0.]),
        feet,
        fill_at,
        fill_light,
    }
}
