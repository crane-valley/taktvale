//! Body-space controls in metres. Strides follow distance, gestures follow accepted turns.
use super::{Gesture, Picture, Pose, V, ease};
use crate::performance::CONTACT;
use std::f32::consts::{PI, TAU};

pub(super) fn rotation(yaw: f32, pitch: f32, roll: f32) -> [V; 3] {
    let (s, c) = roll.sin_cos();
    let (u, v) = pitch.sin_cos();
    [V(c, v * s, u * s), V(-s, v * c, u * c), V(0., -u, v)].map(|p| p.offset(yaw))
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    pub travel: f32,
    pub lift: f32,
    pub tilt: f32,
}

// The planted half cancels root travel exactly on a straight. Match that
// velocity at both ends of the swing so the toe never snaps at touchdown.
pub(super) fn step(phase: f32, stride: f32, height: f32, drive: f32) -> Step {
    let t = phase.rem_euclid(1.) * 2.;
    let arc = (t - 1.).max(0.);
    let sweep = (PI * arc).sin();
    Step {
        travel: (0.5 - t + 2. * ease(arc)) * (stride * 0.5 * drive),
        lift: sweep * sweep * height * drive,
        tilt: 0.33 * (TAU * arc).sin() * sweep * drive,
    }
}

pub(super) const WALK: f32 = 0.58;

pub(super) struct Body {
    pub feet: V,
    pub yaw: f32,
    pub hips: V,
    pub twist: f32,
    pub lean: f32,
    pub bank: f32,
    pub turn: f32,
    pub nod: f32,
    pub tilt: f32,
    pub boot_rise: f32,
    pub phase: f32,
    pub drive: f32,
    pub grip: Option<f32>,
    pub load: V,
    pub windup: f32,
    pub follow: f32,
    pub swing: f32,
    pub recoil: f32,
    pub hammer: bool,
    pub blink: f32,
}

impl Body {
    pub fn solve(picture: &Picture, i: usize, pose: Pose) -> Self {
        let m = picture.workers[i];
        let phase = m.distance / WALK;
        let (feet, plant) = picture.stance(i);
        let drive = m.drive * (1. - plant);
        let turning = m.turning * (1. - plant);
        let angle = phase * TAU;
        let stride = angle.cos() * drive;
        let sway = angle.sin() * drive;
        let bounce = (angle.sin().powi(2) - 0.55) * drive;
        let time = picture.time();
        let breath = (time * 0.24 + i as f32 * 2.39).sin();
        let lift = picture.age(m.pickup).map_or(1., |t| ease(t / 3.8));
        let set_down = picture.age(m.unload).map_or(0., |t| 1. - ease(t / 3.5));
        let weight = if picture.carried[i] > 0 { 1. } else { 0. };
        let dip = weight * (1. - lift) + set_down;
        let carry = V(
            -0.012 * sway,
            0.407 + 0.013 * (angle * 2. - 0.85).sin() * drive - 0.095 * dip,
            0.193 + 0.012 * bounce + 0.014 * dip,
        );
        let (age, hammer) = m.last_swing.map_or((12., false), |(at, build)| {
            ((picture.tick - at) as f32 + picture.fraction, build)
        });
        let strength = 1. - weight;
        let swing = ease(age / 1.95) * (1. - ease((age - 6.1) / 4.65)) * strength;
        let strike = ease((age - 2.05) / (CONTACT - 2.05));
        let windup = swing * (1. - strike);
        let follow = swing * strike;
        let recoil =
            (1. - ease((age - CONTACT) / 2.7)) * ((age - CONTACT).max(0.) * 4.2).sin() * follow;
        let cheer = if pose.gesture == Gesture::Cheer {
            pose.reach
        } else {
            0.
        };
        let wave = if pose.gesture == Gesture::Wave {
            pose.reach
        } else {
            0.
        };
        let warm = if pose.gesture == Gesture::Warm {
            pose.reach
        } else {
            0.
        };
        let jump = pose.beat.max(0.) * cheer;
        let crouch = pose.beat.min(0.).powi(2) * cheer;
        let boot_rise = 0.112 * jump;
        let weight_shift = 0.021 * sway - 0.024 * wave + 0.024 * windup - 0.034 * follow;
        let hips = V(
            weight_shift,
            0.331 + 0.033 * bounce + boot_rise
                - 0.047 * crouch
                - 0.048 * follow
                - 0.052 * dip
                - 0.015 * warm
                + 0.005 * breath * (1. - drive)
                - 0.011 * weight,
            -0.024 * windup + 0.055 * follow - 0.013 * dip,
        );
        let yaw_diff = m.aim - pose.yaw;
        let lean = 0.087 * drive - 0.071 * weight + 0.19 * dip - 0.22 * windup
            + 0.46 * follow
            + 0.02 * breath
            + 0.14 * warm
            + 0.12 * crouch
            - 0.10 * jump
            - 0.068 * recoil;
        let twist = -stride * (0.19 - 0.10 * weight) + 0.48 * windup - 0.35 * follow - 0.128 * wave
            + turning * 0.14;
        let bank =
            -0.075 * sway - 0.078 * windup + 0.065 * follow + 0.15 * wave * (0.7 + 0.3 * pose.beat)
                - 0.085 * turning;
        let turn = pose.turn - twist * 0.70 + 0.08 * turning + 0.09 * wave * pose.beat;
        let nod = pose.pitch - 0.62 * lean + 0.034 * breath + 0.062 * warm * pose.beat
            - 0.07 * jump
            + 0.065 * follow
            - 0.036 * weight
            - 0.043 * drive * (2. * angle - 0.93).sin();
        let tilt = -bank * 0.66 + 0.105 * wave + 0.054 * pose.beat * cheer + 0.028 * breath;
        let eye = (time + i as f32 * 8.3).rem_euclid(29. + i as f32 * 1.5);
        let blink =
            (1. - ease((eye - 11.5).abs() / 0.87)).max(1. - ease((age - CONTACT).abs() / 0.62));
        Self {
            feet,
            yaw: pose.yaw + yaw_diff.sin().atan2(yaw_diff.cos()) * swing * (1. - 0.45 * drive),
            hips,
            twist,
            lean,
            bank,
            turn,
            nod,
            tilt,
            boot_rise,
            phase,
            drive,
            grip: match picture.carried[i] {
                0 => None,
                1 => Some(0.),
                _ => Some(0.066),
            },
            load: carry,
            windup,
            follow,
            swing,
            recoil,
            hammer,
            blink,
        }
    }

    pub fn foot(&self, s: f32) -> (V, f32) {
        let step = step(
            self.phase + if s < 0. { 0.5 } else { 0. },
            WALK,
            0.078,
            self.drive,
        );
        let pitch = step.tilt + 0.84 * self.boot_rise;
        let y = 0.046 + step.lift + self.boot_rise + 0.088 * pitch.sin().abs();
        let z = 0.020 + step.travel + s * (self.swing * 0.052 + self.boot_rise * 0.29);
        (
            V(
                s * (0.078 + self.boot_rise * 0.28 + 0.021 * self.swing),
                y,
                z,
            ),
            pitch,
        )
    }

    pub fn hand(&self, s: f32, shoulder: V) -> (V, V) {
        let reach = (self.phase * TAU - 0.22).cos() * self.drive * s;
        let idle = V(
            s * 0.165,
            0.333 + 0.038 * reach.abs(),
            0.021 - 0.124 * reach,
        );
        let hand = if let Some(front) = self.grip {
            self.load + V(s * 0.126, -0.047, front - 0.007)
        } else if s > 0. {
            idle * (1. - self.swing)
                + V(0.226, 0.703, -0.081) * self.windup
                + V(0.162, 0.405 + 0.046 * self.recoil, 0.213) * self.follow
        } else {
            idle + V(-0.059, 0.106, 0.163) * self.windup + V(-0.091, 0.085, -0.125) * self.follow
        };
        let axis = (hand - shoulder).unit();
        let pole = V(s * 0.87, -0.84, -0.96);
        let bend = (pole - axis * axis.dot(pole)).unit();
        let d = (hand - shoulder).length() * 0.5;
        let elbow =
            shoulder.blend(hand, 0.5) + bend * (0.129_f32.powi(2) - d * d).max(0.00040).sqrt();
        (elbow, hand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planted_feet_cancel_straight_line_travel_and_swing_clear() {
        for stride in [WALK, 0.542] {
            let origin = step(0., stride, 0.07, 1.);
            for i in 0..=100 {
                let t = i as f32 * 0.01;
                let pose = step(t, stride, 0.07, 1.);
                if t <= 0.5 {
                    assert_eq!(pose.lift, 0.);
                    assert_eq!(pose.tilt, 0.);
                    assert!((pose.travel + stride * t - origin.travel).abs() < 1e-6);
                } else if t < 1. {
                    assert!(pose.lift > 0.);
                }
                let rest = step(t, stride, 0.07, 0.);
                assert_eq!((rest.travel, rest.lift, rest.tilt), (0., 0., 0.));
            }
            assert_eq!(origin.travel, step(1., stride, 0.07, 1.).travel);
        }
    }
}
