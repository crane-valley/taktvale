use crate::{gpu::Mode, math::*, mesh::*, play::Play, world::Stage};
use std::f32::consts::{FRAC_PI_2, TAU};
use taktvale_action::{
    room3::Room,
    space3::{HEIGHT, METRE, RADIUS},
};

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

fn joint(a: V, b: V, lengths: [f32; 2], bend: V) -> V {
    let [first, second] = lengths;
    let reach = (b - a).length().max(0.01);
    let towards = (b - a).unit();
    let axis = (bend - towards * towards.dot(bend)).unit();
    let from = ((first * first - second * second + reach * reach) / (2. * reach))
        .clamp(reach * 0.21, reach * 0.79);
    a + towards * from + axis * (first * first - from * from).max(0.).sqrt()
}

fn segment(from: V, to: V, length: f32, right: V, sign: f32) -> [V; 3] {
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
    let hip = feet + Y * (0.804 - dip + 0.009 * breath);
    let lean = 0.039 + 0.091 * sway.abs() + 0.23 * swing + 0.8 * lower;
    let up = (Y + front * lean).unit();
    let cross = right.offset(0.136 * sway - 0.27 * swing);
    let back = cross.cross(up).unit();
    let axes = [up.cross(back), up, back];
    let shades = [cloak, 0x79f6da, 0xf69545];
    m.draws.push(Draw::new("tunic", hip, axes, shades));
    let cape = hip + up * 0.434 + back * 0.137;
    let flutter = (time * 4.53 + 0.46).sin();
    let flight = if air { 0.51 } else { 0.18 * gait } + swing * 0.22;
    m.draws.push(Draw::new("mantle", cape, axes, shades).flex(
        back * (0.061 + flight + 0.041 * flutter)
            + Y * (0.32 * flight + lower * 0.57)
            + right * (0.117 * sway + 0.046 * flutter),
    ));
    let head = hip + up * 0.677 + front * 0.031;
    let nod = (Y + front * (0.057 + 0.037 * breath + 0.25 * lower) + right * (0.035 * sway)).unit();
    let side = nod.cross(-front).unit();
    let face = [side, nod, side.cross(nod)];
    m.draws.push(Draw::new("mask", head, face, shades));
    m.draws.push(
        Draw::new("hat", head - Y * 0.006, face, shades).flex(
            right * (0.067 * sway + 0.031 * flutter) - front * (0.053 * gait + 0.013 * breath),
        ),
    );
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
            + front * (0.271 * phase - side * (0.039 + swing * 0.11 + lower * 0.41));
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
        let hand = relaxed.blend(raised, reach);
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
            let blade = blade_tip.map_or_else(
                || (front * 0.62 + right * 0.45 - Y * 0.45).unit(),
                |tip| tip - hand,
            );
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
}

fn lantern(m: &mut Mesh, p: V, t: f32, on: bool) {
    let c = if on { 0x72f5dc } else { 0xffad2e };
    let pulse = 0.06 * (t * 3.7 + p.0).sin();
    let peak = p + Y * pulse;
    m.light(peak, 4.25, c, if on { 2.25 } else { 1.68 } + pulse);
    m.feet.push((p - Y * 0.986, 0.72));
    let base = p - Y * 0.986;
    m.taper(base, base + Y * 0.18, [0.32, 0.215], 8, 0x414f5a, STONE);
    m.taper(
        base + Y * 0.15,
        base + Y * 0.22,
        [0.28, 0.28],
        8,
        0xf0a046,
        GOLD,
    );
    m.halo(base + Y * 0.031, X, Z, 0.612, c, GLOW);
    m.halo(base + Y * 0.032, X, Z, 0.738, 0x825c3a, GOLD);
    m.taper(peak, peak + Y * 0.484, [0.254, 0.], 6, c, GLOW);
    m.taper(
        peak - Y * 0.393,
        peak,
        [0., 0.254],
        6,
        if on { 0x47d2d5 } else { 0xe98920 },
        GLOW,
    );
    let x = X.offset(t * 0.87);
    m.halo(peak, x, Y, 0.495, c, GLOW);
    m.halo(peak, X, Z, 0.33, 0xffefb1, GLOW);
    for i in 0..8 {
        let a = TAU * i as f32 / 8.;
        let p = peak + X.offset(a + t * 0.51) * 0.61 + Y * ((a + t * 0.25).fract() * 1.37 - 0.44);
        m.stone(p, V(0.022, 0.044, 0.022), 4, 0xffe9a4, GLOW);
    }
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

pub fn actors(room: &Room, stage: &Stage, play: &Play, mode: Mode) -> Mesh {
    let mut m = Mesh::default();
    let state = play.state();
    let p = metres(state.body.feet().world(), stage.origin);
    let t = state.tick as f32 / 60.;
    for b in &room.scene().beacons {
        lantern(
            &mut m,
            metres(b.at, stage.origin),
            t,
            state.lit & (1 << (b.id - 1)) != 0,
        );
    }
    if mode == Mode::Contact {
        capsule(&mut m, p);
        for s in room.space().solids() {
            let hit = play
                .events()
                .is_some_and(|e| e.contacts.iter().any(|c| c.solid == s.id));
            let offset = V(0.014, 0.014, 0.014);
            m.outline(
                metres(s.min, stage.origin) - offset,
                metres(s.max, stage.origin) + offset,
                if hit { 0xff9239 } else { 0x57b2c7 },
                if hit { 0.038 } else { 0.014 },
            );
        }
        if let Some(events) = play.events() {
            for c in &events.contacts {
                let at = metres(c.at, stage.origin);
                let axis = match c.axis {
                    taktvale_action::space3::Axis::X => X,
                    taktvale_action::space3::Axis::Z => Z,
                    taktvale_action::space3::Axis::Y => Y,
                };
                let start = at + Y * 0.66;
                let end = start - axis * c.requested.signum() as f32 * 0.8;
                m.rod(start, end, 0.028, 0xffac36, WIRE);
                let tip = end - axis * c.requested.signum() as f32 * 0.21;
                m.taper(end, tip, [0.087, 0.], 6, 0xffac36, WIRE);
            }
        }
    } else {
        traveller(
            &mut m,
            &Walker {
                feet: p,
                time: t,
                lower: 0.,
                yaw: play.facing,
                stride: play.stride,
                air: state.body.support().is_none(),
                cloak: 0xdb4930,
                swing: 0.,
                blade_tip: None,
            },
        );
    }
    if stage.original && room.complete(state) {
        for i in 0..6 {
            m.halo(
                V(4., 2.15, -11.5),
                X,
                Y,
                1.36 + 0.31 * (t + i as f32).sin(),
                0x80ffe8,
                GLOW,
            );
        }
    }
    m
}
