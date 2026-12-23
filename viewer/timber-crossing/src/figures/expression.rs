use super::{CLOTH, Figure, INK, Pose, V, X, Y, Z};
use crate::acting::{Face, Gesture};

pub(super) fn arm(pose: Pose, shoulder: V, side: f32) -> Option<(V, V)> {
    if pose.reach <= 0.
        || pose.gesture == Gesture::None
        || (pose.gesture == Gesture::Wave && side < 0.)
    {
        return None;
    }
    // Sweep each segment from the hanging pose. Linear interpolation from
    // hip to hat would pull the wrist through the shoulder mid-gesture.
    let (lift, bend, out) = match pose.gesture {
        Gesture::Warm => (
            0.88 + 0.12 * pose.beat * side,
            1.90 + 0.22 * pose.beat,
            0.075 + 0.19 * pose.beat,
        ),
        Gesture::Wave => (1.94 + 0.13 * pose.beat, 2.58 + 0.54 * pose.beat, 1.14),
        Gesture::Cheer => (
            1.92 + 0.43 * pose.beat,
            2.56 + 0.54 * pose.beat + 0.08 * side,
            1.17,
        ),
        Gesture::None => return None,
    };
    let segment = |base: f32, target: f32, length: f32| {
        let a = base + (target - base) * pose.reach;
        let away = 1.24 + (out - 1.24) * pose.reach;
        let (s, c) = a.sin_cos();
        (Z.offset(side * away) * s - Y * c) * length
    };
    let elbow = shoulder + segment(0.31, lift, 0.112);
    let hand = elbow + segment(0.075, bend, 0.105);
    Some((elbow, hand))
}

pub(super) fn palm(f: &mut Figure<'_>, elbow: V, hand: V, side: f32, skin: u32, p: Pose) {
    let wrist = (hand - elbow).unit();
    let along = if p.gesture == Gesture::Wave {
        (wrist - X * (0.15 * p.beat * p.reach) + Z * 0.08).unit()
    } else if p.gesture == Gesture::Warm {
        (wrist + Y * ((0.86 + 0.24 * p.beat * side) * p.reach)).unit()
    } else {
        wrist
    };
    let palm = hand + along * 0.008;
    let across = if p.gesture == Gesture::Wave {
        along.cross(Z).unit() * side
    } else {
        X * side
    };
    f.round(hand, V(0.033, 0.034, 0.032), skin, CLOTH);
    let thumb = palm - across * 0.033 + Z * 0.012;
    f.round(thumb, V(0.014, 0.019, 0.014), skin, CLOTH);
    if matches!(p.gesture, Gesture::Wave | Gesture::Warm) {
        for digit in 0..4 {
            let row = digit as f32 - 1.5;
            let base = palm + across * (row * 0.014) + along * 0.01;
            let tip = base
                + along * ((0.040 - 0.007 * row.abs()) * p.reach)
                + across * (row * 0.004 * p.reach);
            f.taper(base, tip, [0.009, 0.007], skin, CLOTH);
            f.round(tip, V(0.007, 0.008, 0.007), skin, CLOTH);
        }
    }
}

pub(super) fn mouth(f: &mut Figure<'_>, h: V, p: Pose) {
    let bend = match p.face {
        Face::Smile => 0.014,
        Face::Joy => 0.016,
        Face::Worry => -0.013,
        _ => 0.,
    } * p.weight;
    let mid = h + V(0., -0.048 - bend * 0.35, 0.111);
    if p.face == Face::Joy && p.weight > 0. {
        f.round(
            mid,
            V(0.022, 0.005 + 0.010 * p.weight, 0.007),
            0x6b2335,
            CLOTH,
        );
        f.round(
            mid - Y * 0.006 + Z * 0.006,
            V(0.014, 0.006 * p.weight, 0.004),
            0xeb776b,
            CLOTH,
        );
    }
    for s in [-1., 1.] {
        let corner = mid + X * (s * 0.027) + Y * bend - Z * 0.002;
        let inner = mid + X * (s * 0.015) + Y * (bend * 0.29);
        f.taper(mid, inner, [0.0035, 0.0034], 0x6a2a2a, CLOTH);
        f.taper(inner, corner, [0.0034, 0.0018], 0x6a2a2a, CLOTH);
    }
}

pub(super) fn eye(f: &mut Figure<'_>, h: V, s: f32, p: Pose, blink: f32) {
    let centre = h + V(s * 0.051, 0.005, 0.106);
    let out = V(s * 0.34, 0., 0.94);
    let side = V(s * 0.94, 0., -0.34);
    let close = if matches!(p.face, Face::Joy | Face::Rest) {
        p.weight
    } else {
        0.
    };
    let close = close.max(blink);
    if close > 0.72 {
        let arch = if p.face == Face::Joy { 0.012 } else { -0.006 };
        let mid = centre + Y * (arch * close) + Z * 0.003;
        f.taper(centre - side * 0.018, mid, [0.003, 0.005], INK, CLOTH);
        f.taper(mid, centre + side * 0.018, [0.005, 0.003], INK, CLOTH);
    } else {
        let y = 1. - close;
        f.round(centre, V(0.019, 0.026 * y, 0.011), 0x271326, CLOTH);
        f.round(
            centre - Y * (0.008 * y) + out * 0.006,
            V(0.015, 0.014 * y, 0.008),
            0x984922,
            CLOTH,
        );
        f.round(
            centre + out * 0.009,
            V(0.0115, 0.019 * y, 0.007),
            INK,
            CLOTH,
        );
        f.round(
            centre + out * 0.016 + Y * (0.008 * y) - X * 0.004,
            V(0.005, 0.006 * y, 0.003),
            0xfff3df,
            crate::mesh::GLOW,
        );
        f.round(
            centre + out * 0.012 - Y * (0.011 * y) + side * 0.006,
            V(0.003, 0.003 * y, 0.002),
            0xf9c072,
            crate::mesh::GLOW,
        );
        f.taper(
            centre + side * 0.012 + Y * 0.013 * y,
            centre + side * 0.025 + Y * 0.020 * y,
            [0.0055, 0.001],
            INK,
            CLOTH,
        );
    }
    let tilt = if p.face == Face::Worry {
        0.012 * p.weight
    } else {
        0.
    };
    let brow = centre + Y * 0.04 - Z * 0.002;
    f.taper(
        brow - side * 0.017 + Y * tilt,
        brow + Y * 0.004,
        [0.003, 0.0055],
        0x5d2b21,
        CLOTH,
    );
    f.taper(
        brow + Y * 0.004,
        brow + side * 0.018 - Y * (0.002 + tilt * 0.4),
        [0.0055, 0.0015],
        0x5d2b21,
        CLOTH,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_keeps_its_reach_and_leaves_the_other_hand_free() {
        for gesture in [Gesture::Wave, Gesture::Warm, Gesture::Cheer] {
            for i in 0..=10 {
                for beat in [-1., 0., 1.] {
                    for side in [-1., 1.] {
                        let p = Pose {
                            gesture,
                            reach: i as f32 / 10.,
                            beat,
                            ..Pose::default()
                        };
                        let shoulder = V(0.119 * side, 0.534, 0.006);
                        let arm = arm(p, shoulder, side);
                        if i == 0 || gesture == Gesture::Wave && side < 0. {
                            assert_eq!(arm, None);
                        } else {
                            let (elbow, hand) = arm.unwrap();
                            assert!(((elbow - shoulder).length() - 0.112).abs() < 0.00001);
                            assert!(((hand - elbow).length() - 0.105).abs() < 0.00001);
                            assert!(hand.0 * side > 0.09);
                        }
                    }
                }
            }
        }
    }
}
