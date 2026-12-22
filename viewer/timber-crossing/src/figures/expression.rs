use super::{CLOTH, Figure, INK, Pose, STONE, V, X, Y, Z};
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
        Gesture::Warm => (0.84, 1.76 + 0.09 * pose.beat, 0.08),
        Gesture::Wave => (1.82 + 0.08 * pose.beat, 2.99 + 0.47 * pose.beat, 1.21),
        Gesture::Cheer => (1.98 + 0.10 * pose.beat, 2.63 + 0.17 * pose.beat, 1.17),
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
    let along = (hand - elbow).unit();
    let palm = hand + along * 0.008;
    let across = if p.gesture == Gesture::Wave {
        along.cross(Z).unit() * side
    } else {
        X * side
    };
    f.round(hand, V(0.033, 0.034, 0.032), skin, CLOTH);
    let thumb = palm - across * 0.033 + Z * 0.012;
    f.round(thumb, V(0.014, 0.019, 0.014), skin, CLOTH);
    if p.gesture == Gesture::Wave {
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
    let color = 0x854c40;
    if p.face == Face::Neutral || p.weight <= 0. {
        f.round(
            h + V(0.006, -0.039, 0.086),
            V(0.025, 0.006, 0.009),
            color,
            CLOTH,
        );
        return;
    }
    let bend = match p.face {
        Face::Smile => 0.013,
        Face::Joy => 0.018,
        Face::Worry => -0.011,
        _ => 0.,
    } * p.weight;
    let mid = h + V(0., -0.044 - bend * 0.35, 0.092);
    if p.face == Face::Joy {
        f.round(
            mid + Y * 0.001,
            V(0.021, 0.005 + 0.010 * p.weight, 0.007),
            0x783634,
            CLOTH,
        );
        f.round(
            mid - Y * 0.006,
            V(0.013, 0.005 * p.weight, 0.0075),
            0xd87b68,
            CLOTH,
        );
    }
    for side in [-1., 1.] {
        let inner = mid + X * (side * 0.018) + Y * (bend * 0.32) - Z * 0.001;
        let corner = mid + X * (side * 0.030) + Y * bend - Z * 0.004;
        f.taper(mid, inner, [0.0045, 0.004], color, CLOTH);
        f.taper(inner, corner, [0.004, 0.002], color, CLOTH);
    }
}

pub(super) fn eye(f: &mut Figure<'_>, h: V, s: f32, p: Pose) {
    let centre = h + V(s * 0.039, 0.023, 0.092);
    let close = if matches!(p.face, Face::Joy | Face::Rest) {
        p.weight
    } else {
        0.
    };
    if close > 0.5 {
        let arch = if p.face == Face::Joy { 0.010 } else { -0.005 };
        let middle = centre + Y * (arch * close) + Z * 0.002;
        let inner = centre - X * (s * 0.015) + Z * 0.004;
        let outer = centre + X * (s * 0.015) - Z * 0.005;
        f.taper(inner, middle, [0.0035, 0.005], INK, STONE);
        f.taper(middle, outer, [0.005, 0.0035], INK, STONE);
    } else {
        f.round(centre, V(0.011, 0.014 * (1. - close), 0.009), INK, STONE);
        if p.face != Face::Neutral {
            f.round(
                centre + V(-0.002, 0.004, 0.008),
                V(0.003, 0.004, 0.002) * p.weight,
                0xfff5db,
                STONE,
            );
        }
    }
    if p.face == Face::Worry {
        let at = centre + V(0., 0.024, -0.009);
        f.taper(
            at + V(-s * 0.014, 0.009 * p.weight, 0.006),
            at + V(s * 0.015, -0.003 * p.weight, -0.006),
            [0.005 * p.weight, 0.003 * p.weight],
            0x513527,
            CLOTH,
        );
    }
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
