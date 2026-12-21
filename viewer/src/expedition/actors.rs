use crate::{gpu::Mode, math::*, mesh::*, play::Play, world::Stage};
use std::f32::consts::{FRAC_PI_2, TAU};
use taktvale_action::{
    room3::Room,
    space3::{HEIGHT, METRE, RADIUS},
};

pub struct Walker {
    pub feet: V,
    pub yaw: f32,
    pub stride: f32,
    pub air: bool,
    pub cloak: u32,
    pub swing: f32,
    pub blade_tip: Option<V>,
}

pub fn traveller(m: &mut Mesh, pose: &Walker) {
    let Walker {
        feet,
        yaw,
        stride,
        air,
        cloak,
        swing,
        blade_tip,
    } = *pose;
    if !air {
        m.feet.push((feet, 0.64));
    }
    let front = (-Z).offset(yaw);
    let right = X.offset(yaw);
    let sway = if air { 0.48 } else { stride.sin() };
    let torso = feet + Y * (0.78 + 0.045 * sway.abs());
    let dark = 0x232b3e;
    let bronze = 0xd78c3a;
    let skin = 0xa5573c;
    let wool = 0xffd889;
    // Feet follow opposing arcs. The planted foot stays on the support plane.
    for sign in [-1., 1.] {
        let phase = sign * sway;
        let hip = torso + right * (0.115 * sign);
        let knee = hip - Y * 0.31 + front * (0.08 + phase * 0.21);
        let lift = if air {
            0.19 + sign * 0.086
        } else {
            (sign * stride.cos()).max(0.) * sway.abs() * 0.34
        };
        let ankle = feet + right * (0.128 * sign) + Y * (0.125 + lift) + front * (phase * 0.31);
        m.taper(hip, knee, [0.13, 0.095], 7, dark, CLOTH);
        m.taper(knee, ankle, [0.102, 0.085], 7, 0x59382b, WOOD);
        m.rod(knee - Y * 0.035, knee - Y * 0.09, 0.11, bronze, GOLD);
        m.stone(
            ankle + front * 0.045,
            V(0.129, 0.117, 0.148),
            7,
            0x39272a,
            WOOD,
        );
    }
    let shoulder = torso + Y * 0.46 + front * 0.033;
    m.taper(
        torso - Y * 0.085,
        shoulder,
        [0.224, 0.254],
        9,
        0x254055,
        CLOTH,
    );
    m.taper(
        torso - Y * 0.068,
        torso + Y * 0.11,
        [0.262, 0.209],
        10,
        cloak,
        CLOTH,
    );
    m.rod(torso + Y * 0.108, torso + Y * 0.187, 0.232, 0x67412b, WOOD);
    m.box_axes(
        torso + Y * 0.14 + front * 0.222,
        right * 0.124,
        Y * 0.09,
        front * 0.046,
        bronze,
        GOLD,
    );
    for sign in [-1., 1.] {
        let arm = shoulder + right * (0.258 * sign);
        let elbow = arm + right * (0.084 * sign)
            - Y * (0.219 + 0.04 * sign * sway)
            - front * (sign * sway * 0.162);
        let reach = if sign > 0. { swing } else { 0. };
        let hand = elbow
            + front * (0.135 - sign * sway * 0.112 + reach * 0.23)
            + Y * (-0.201 + reach * 0.36);
        m.rod(arm, elbow, 0.097, 0x263e51, CLOTH);
        m.stone(arm, V(0.154, 0.128, 0.159), 8, bronze, GOLD);
        m.taper(elbow, hand, [0.099, 0.071], 7, skin, WOOD);
        m.stone(hand, V(0.089, 0.099, 0.089), 6, 0x37282c, WOOD);
        if sign > 0. {
            let rest =
                (front * (0.52 + reach * 0.48) + right * 0.28 + Y * (-0.46 + reach * 0.56)).unit();
            let tip = blade_tip.unwrap_or(hand + rest * 1.02);
            let dir = blade_tip.map_or(rest, |v| (v - hand).unit());
            m.rod(hand - dir * 0.18, hand + dir * 0.135, 0.033, 0x533e34, WOOD);
            m.rod(
                hand + dir * 0.12 - right * 0.14,
                hand + dir * 0.12 + right * 0.14,
                0.034,
                bronze,
                GOLD,
            );
            m.taper(hand + dir * 0.15, tip, [0.083, 0.004], 4, 0xc6eeeb, GOLD);
        }
    }
    let head = shoulder + Y * 0.287;
    m.stone(head, V(0.264, 0.274, 0.268), 10, 0x153047, STONE);
    m.taper(
        head + front * 0.125,
        head + front * 0.24,
        [0.213, 0.183],
        10,
        0x142534,
        STONE,
    );
    for side in [-1., 1.] {
        let eye = head + front * 0.244 + right * (0.076 * side);
        m.rod(eye - Y * 0.03, eye + Y * 0.036, 0.017, 0xffedac, GLOW);
    }
    m.taper(
        head + Y * 0.036,
        head + Y * 0.24,
        [0.316, 0.171],
        10,
        cloak,
        CLOTH,
    );
    m.rod(head + Y * 0.048, head + Y * 0.086, 0.311, bronze, GOLD);
    m.stone(head + Y * 0.238, V(0.175, 0.082, 0.184), 8, cloak, CLOTH);
    m.taper(
        shoulder - Y * 0.01,
        shoulder + Y * 0.122,
        [0.282, 0.251],
        10,
        wool,
        CLOTH,
    );

    let back = shoulder - front * 0.182;
    let tail = torso - Y * 0.125 - front * (0.38 + sway.abs() * 0.18) + right * 0.08 * sway;
    let middle = back.blend(tail, 0.64) - front * 0.07;
    let edge = right * 0.29;
    for sign in [-1., 1.] {
        m.quad(
            [back, back + edge * sign, tail + edge * sign * 1.18, middle],
            -front,
            cloak,
            CLOTH,
        );
        m.tri(
            [middle, tail + edge * sign * 1.18, tail - Y * 0.12],
            -front,
            cloak,
            CLOTH,
        );
        m.rod(
            tail + edge * sign * 1.18,
            tail - Y * 0.12,
            0.022,
            wool,
            CLOTH,
        );
    }
    let crest = middle - front * 0.02 + Y * 0.122;
    m.quad(
        [
            crest + Y * 0.13,
            crest + right * 0.101,
            crest - Y * 0.12,
            crest - right * 0.101,
        ],
        -front,
        wool,
        GLOW,
    );
    let pack = back - Y * 0.109 - front * 0.132;
    m.rod(
        pack - right * 0.26,
        pack + right * 0.26,
        0.1,
        0x5a473a,
        WOOD,
    );
    for k in [-0.162, 0.162] {
        m.rod(
            pack + right * k,
            pack + right * (k + 0.035),
            0.109,
            bronze,
            GOLD,
        );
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
