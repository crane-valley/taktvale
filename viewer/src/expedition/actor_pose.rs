use crate::{math::*, mesh::*};
use std::f32::consts::{FRAC_PI_2, TAU};
use taktvale_action::space3::{HEIGHT, METRE, RADIUS};

pub struct Walker {
    pub feet: V,
    pub time: f32,
    pub lower: f32,
    pub yaw: f32,
    pub stride: f32,
    pub air: bool,
    pub cloak: u32,
    pub swing: f32,
    pub blade_tip: Option<V>,
}

pub(crate) fn joint(a: V, b: V, lengths: [f32; 2], bend: V) -> V {
    let [first, second] = lengths;
    let reach = (b - a).length().max(0.01);
    let towards = (b - a).unit();
    let axis = (bend - towards * towards.dot(bend)).unit();
    let from = ((first * first - second * second + reach * reach) / (2. * reach))
        .clamp(reach * 0.21, reach * 0.79);
    a + towards * from + axis * (first * first - from * from).max(0.).sqrt()
}

pub(crate) fn segment(from: V, to: V, length: f32, right: V, sign: f32) -> [V; 3] {
    let along = (to - from).unit();
    let hint = if along.dot(right).abs() > 0.986 {
        Y
    } else {
        right
    };
    let z = along.cross(hint).unit();
    let x = z.cross(along);
    [x * sign, (to - from) * (1. / length), z]
}

pub fn traveller(m: &mut Mesh, pose: &Walker) {
    pose_traveller(m, pose, None);
}

pub struct Reach {
    pub toward: V,
    pub weight: f32,
    pub lean: f32,
}

pub(crate) fn guide_arm(shoulder: V, rest: V, reach: &Reach) -> V {
    let desired = rest.blend(reach.toward, reach.weight);
    let delta = desired - shoulder;
    let length = delta.length();
    if length < 0.0001 {
        return shoulder - Y * 0.16;
    }
    shoulder + delta * (length.clamp(0.16, 0.505) / length)
}

/// Return the free glove position after fitting the two arm segments.
pub fn pose_traveller(m: &mut Mesh, pose: &Walker, action: Option<&Reach>) -> V {
    perform(m, pose, action, &Effort::default())
}

/// Additional motion in world space. Feet stay on their own support when the upper body recoils.
#[derive(Clone, Copy, Default)]
pub struct Effort {
    pub hips: V,
    pub lean: V,
    pub twist: f32,
    pub nod: V,
    pub gaze: f32,
    pub lead: V,
    pub brace: V,
    pub drag: V,
    pub mantle: V,
    pub plume: V,
    pub relax_blade: f32,
}

pub fn fight(m: &mut Mesh, pose: &Walker, effort: &Effort) {
    perform(m, pose, None, effort);
}

fn perform(m: &mut Mesh, pose: &Walker, action: Option<&Reach>, effort: &Effort) -> V {
    let mut glove = V::default();
    use crate::rig::Draw;
    let Walker {
        feet,
        yaw,
        stride,
        time,
        air,
        cloak,
        swing,
        blade_tip,
        lower,
    } = *pose;
    if !air {
        m.feet.push((feet, 0.64));
    }
    let front = (-Z).offset(yaw);
    let right = X.offset(yaw);
    let (sine, cosine) = stride.sin_cos();
    let gait = if stride == 0. { 0. } else { 1. };
    let sway = if air { 0.62 } else { sine };
    let breath = (time * 2.8).sin();
    let dip = 0.025 * sway.abs() + swing * 0.047 + lower;
    let hip = feet + Y * (0.804 - dip + 0.009 * breath) + effort.hips;
    let mut lean = 0.039 + 0.091 * sway.abs() + 0.23 * swing + 0.8 * lower;
    if let Some(reach) = action {
        lean += reach.lean;
    }
    let up = (Y + front * lean + effort.lean).unit();
    let cross = right.offset(0.136 * sway - 0.27 * swing + effort.twist);
    let back = cross.cross(up).unit();
    let axes = [up.cross(back), up, back];
    let shades = [cloak, 0x79f6da, 0xf69545];
    m.draws.push(Draw::new("tunic", hip, axes, shades));
    let cape = hip + up * 0.434 + back * 0.137;
    let flight = if air { 0.51 } else { 0.18 * gait } + swing * 0.22;
    m.draws.push(Draw::new("mantle", cape, axes, shades).flex(
        back * (0.061 + flight)
            + Y * (0.32 * flight + lower * 0.57)
            + right * (0.117 * sway)
            + effort.drag
            + effort.mantle,
    ));
    let head = hip + up * 0.677 + front * 0.031;
    let mut head_lean = 0.057 + 0.037 * breath + 0.25 * lower;
    if let Some(reach) = action {
        head_lean += reach.lean * 1.35;
    }
    let nod = (Y + front * head_lean + right * (0.035 * sway) + effort.nod).unit();
    let side = nod.cross(-front.offset(effort.gaze)).unit();
    let face = [side, nod, side.cross(nod)];
    m.draws.push(Draw::new("mask", head, face, shades));
    m.draws
        .push(Draw::new("hat", head - Y * 0.006, face, shades).flex(
            right * (0.067 * sway) - front * (0.053 * gait + 0.013 * breath)
                + effort.drag * 0.45
                + effort.plume,
        ));
    for side in [-1., 1.] {
        let phase = sway * side;
        let root = hip + right * (0.116 * side);
        let lift = if air {
            0.174 + side * 0.083
        } else {
            (side * cosine).max(0.) * 0.186 * gait
        };
        let toe = feet
            + right * ((0.139 + 0.17 * lower) * side)
            + Y * (0.119 + lift)
            + front * (0.271 * phase - side * (0.039 + swing * 0.11 + lower * 0.41))
            + if side < 0. && !air {
                effort.lead
            } else {
                V::default()
            };
        let knee = joint(root, toe, [0.361, 0.35], front + right * (side * 0.27));
        let boot_yaw = yaw - side * (0.107 + lower * 0.29);
        let foot = [X.offset(boot_yaw), Y, Z.offset(boot_yaw)];
        m.draws.push(Draw::new(
            "trouser",
            root,
            segment(root, knee, 0.348, right, side),
            shades,
        ));
        m.draws.push(Draw::new(
            "greave",
            knee,
            segment(knee, toe, 0.338, right, side),
            shades,
        ));
        m.draws.push(Draw::new("boot", toe, foot, shades));
        let shoulder = hip + up * 0.42 + axes[0] * (0.234 * side);
        let reach = if side > 0. { swing } else { 0. };
        let relaxed = shoulder + right * (0.117 * side) - up * (0.427 - 0.067 * phase.abs())
            + front * (0.154 - 0.155 * phase);
        let raised = blade_tip.map_or(shoulder + front * 0.48, |p| {
            shoulder + (p - shoulder).unit() * 0.495
        });
        let mut hand = relaxed.blend(raised, reach);
        if side < 0. {
            if let Some(action) = action {
                hand = guide_arm(shoulder, hand, action);
            }
            if effort.brace != V::default() {
                hand = guide_arm(
                    shoulder,
                    hand,
                    &Reach {
                        toward: hand + effort.brace,
                        weight: 1.,
                        lean: 0.,
                    },
                );
            }
            glove = hand;
        }
        let elbow = joint(
            shoulder,
            hand,
            [0.274, 0.243],
            right * (side * 0.46) - front * 0.78 - Y * 0.23,
        );
        m.draws.push(Draw::new(
            "sleeve",
            shoulder,
            segment(shoulder, elbow, 0.253, right, side),
            shades,
        ));
        m.draws.push(Draw::new(
            "gauntlet",
            elbow,
            segment(elbow, hand, 0.235, right, side),
            shades,
        ));
        m.draws
            .push(Draw::new("glove", hand, [right * side, Y, -front], shades));
        if side > 0. {
            let rest = || (front * 0.62 + right * 0.45 - Y * 0.45).unit();
            let mut blade = blade_tip.map_or_else(rest, |tip| tip - hand);
            if effort.relax_blade > 0. {
                blade = blade.blend(rest(), effort.relax_blade);
            }
            if blade.length() > 0.016 {
                let direction = blade.unit();
                let flat = (right * 0.61 + Y * 0.79).unit();
                let axis = if direction.dot(flat).abs() > 0.98 {
                    front
                } else {
                    flat
                };
                let edge = axis.cross(direction).unit();
                let cross = direction.cross(edge);
                let guard = direction * (blade.length() * 0.42).min(0.165);
                m.draws
                    .push(Draw::new("grip", hand, [cross, direction, edge], shades));
                m.draws.push(Draw::new(
                    "sabre",
                    hand + guard,
                    [cross, blade - guard, edge],
                    shades,
                ));
            }
        }
    }
    glove
}

pub fn capsule(m: &mut Mesh, p: V) {
    let r = RADIUS as f32 / METRE as f32;
    let h = HEIGHT as f32 / METRE as f32;
    let c = 0xa1fff5;
    let bottom = p + Y * r;
    let top = p + Y * (h - r);
    for a in 0..8 {
        let axis = X.offset(a as f32 * TAU / 8.);
        m.rod(bottom + axis * r, top + axis * r, 0.012, c, WIRE);
        for (o, up) in [(bottom, -Y), (top, Y)] {
            let ring = |i: usize| {
                let (s, t) = (FRAC_PI_2 * i as f32 / 8.).sin_cos();
                o + (axis * t + up * s) * r
            };
            for i in 0..8 {
                m.rod(ring(i), ring(i + 1), 0.011, c, WIRE);
            }
        }
    }
    for y in [bottom, top] {
        m.halo(y, X, Z, r, c, WIRE);
    }
}
