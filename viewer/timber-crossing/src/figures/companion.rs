use super::{
    CLOTH, Figure, Mesh, Picture, V, X, Y, Z, ease,
    movement::{rotation, step},
};
use std::f32::consts::TAU;

const COPPER: u32 = 0xeb702a;
const SOCK: u32 = 0x442632;

pub(crate) fn fox(mesh: &mut Mesh, picture: &Picture) {
    let m = picture.animal;
    let time = picture.time();
    let phase = m.distance / 0.542;
    let angle = phase * TAU;
    let stride = angle.cos() * m.drive;
    let bounce = (angle.sin().powi(2) - 0.42) * m.drive;
    let rest = 1. - m.drive;
    let breath = (time * 0.32).sin() * rest;
    let age = picture.age(m.arrival).unwrap_or(99.);
    let listen = ease((age - 2.) / 4.) * (1. - ease((age - 10.) / 6.));
    let sniff = ease((age - 13.) / 2.) * (1. - ease((age - 20.) / 4.));
    let perk = (1. - ease(age / 7.)) * (age * 1.5).sin();
    let pitch = 0.066 * stride + 0.023 * breath + 0.078 * perk;
    let height = 0.026 * bounce + 0.006 * breath - 0.016 * perk;
    let mut root = Figure {
        mesh,
        at: picture.fox,
        basis: rotation(m.yaw, 0., 0.),
    };
    let pivot = Y * 0.26;
    let mut body = root.joint(
        pivot + Y * height,
        0.,
        pitch,
        -0.05 * stride - 0.085 * m.turning,
    );
    body.at = body.at - body.rotate(pivot);
    let plain = [0xffffff; 4];
    let wag = (time * 0.54).sin() * (0.10 + 0.062 * listen) + 0.054 * stride + 0.074 * m.turning;
    let buoy = 0.053 * (time * 0.37 + 0.8).sin() + 0.052 * listen - 0.052 * bounce;
    body.part("fox_tail", V::default(), plain, X * wag + Y * buoy);
    body.part("fox_body", V::default(), plain, V::default());

    let h = V(0., 0.434, 0.238) + Y * (0.009 * breath - 0.014 * bounce - 0.022 * sniff);
    let nose = -0.56 * pitch
        + 0.064 * (2. * angle - 0.75).sin() * m.drive
        + 0.26 * sniff
        + 0.077 * (time * 2.7).sin() * sniff
        - 0.12 * listen;
    let glance =
        (time * 0.22).sin() * 0.115 * rest + 0.45 * listen - 0.15 * sniff + 0.17 * m.turning;
    let cock = 0.34 * listen + 0.043 * breath - 0.11 * perk;
    let mut head = body.joint(h, glance, nose, cock);
    head.part("fox_head", V::default(), plain, V::default());
    for (s, ear) in [(-1., "ear_l"), (1., "ear_r")] {
        let pulse = (time + 3.7 * s).rem_euclid(11.4);
        let flick = (1. - ease((pulse - 1.1).abs() / 0.96)) * 0.066;
        let tip = X * (s * (0.019 * stride + flick + 0.028 * listen * s))
            - Z * (0.027 * m.drive + 0.032 * sniff);
        head.part(ear, V::default(), plain, tip);
    }

    for front in [false, true] {
        let z = if front { 0.156 } else { -0.172 };
        for s in [-1., 1.] {
            let hip = body.point(V(s * 0.088, 0.275, z));
            let phase = phase + if front == (s > 0.) { 0. } else { 0.5 };
            let paw = step(phase, 0.542, 0.068, m.drive);
            let ask = if front && s > 0. { listen } else { 0. };
            let foot = picture.fox
                + V(
                    s * 0.104,
                    0.046 + paw.lift + 0.081 * ask,
                    z + paw.travel + 0.048 * ask,
                )
                .offset(m.yaw);
            let leg = hip - foot;
            let pole = Z.offset(m.yaw) * (if front { -1. } else { 1. });
            let knee_axis = (pole - leg.unit() * leg.unit().dot(pole)).unit();
            let flex = (0.139_f32.powi(2) - 0.25 * leg.dot(leg)).max(0.0004).sqrt();
            let knee = hip.blend(foot, 0.50) + knee_axis * flex;
            let mut limb = Figure {
                mesh: body.mesh,
                at: foot,
                basis: [X, Y, Z],
            };
            limb.taper(
                hip - foot,
                knee - foot,
                [if front { 0.040 } else { 0.055 }, 0.032],
                COPPER,
                CLOTH,
            );
            limb.round(knee - foot, V(0.033, 0.033, 0.033), SOCK, CLOTH);
            limb.taper(knee - foot, V::default(), [0.033, 0.025], SOCK, CLOTH);
            limb.joint(V::default(), m.yaw, paw.tilt + 0.55 * ask, 0.)
                .round(V(0., -0.018, 0.020), V(0.033, 0.027, 0.050), SOCK, CLOTH);
        }
    }
}
