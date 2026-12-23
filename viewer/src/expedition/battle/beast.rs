use super::{aim, models::GuardianPose, units};
use crate::{math::*, mesh::*, rig::Draw};
use std::f32::consts::PI;
use taktvale_action::hunt::{Hunt, Pattern};

#[derive(Default, Debug, Clone, Copy)]
struct Motion {
    turn: f32,
    pitch: f32,
    mouth: f32,
    rear: f32,
    ring: f32,
    warn: bool,
    active: bool,
    crash: bool,
}

impl Motion {
    fn cue(kind: Pattern, age: u32, windup: u16, active: u16, recovery: u16) -> Self {
        let progress = (age as f32 / windup as f32).min(1.);
        let strike = (age.saturating_sub(windup.into()) as f32 / (active - 1) as f32).min(1.);
        let exit = (age.saturating_sub(u32::from(windup) + u32::from(active)) as f32
            / recovery as f32)
            .min(1.);
        let charge = progress * progress * (3. - 2. * progress);
        let raise = charge * (1. - strike);
        let release = (PI * strike).sin();
        let settle = 1. - exit;
        let mut m = Self {
            warn: age < u32::from(windup),
            active: (u32::from(windup)..u32::from(windup + active)).contains(&age),
            mouth: 0.23 * raise + 0.54 * release,
            ..Self::default()
        };
        match kind {
            Pattern::Sweep => {
                m.turn = 0.63 * charge * ((PI * strike).cos()) * settle;
                m.pitch = -0.147 * charge * settle;
            }
            Pattern::Crash => {
                m.crash = m.warn;
                m.rear = raise;
                m.pitch = raise * 0.185 - release * 0.245;
                m.ring = 0.171 * charge * settle * (strike * 2. * PI).cos();
            }
            Pattern::Ripple => {
                m.pitch = 0.298 * raise - 0.171 * release;
                m.ring = charge
                    * (0.052 + 0.229 * strike)
                    * (strike * 4. * PI + progress * PI).sin()
                    * settle;
                m.mouth = 0.58 * raise + 0.43 * release;
            }
        }
        m
    }
}

#[derive(Clone, Copy)]
pub(super) struct Guardian {
    ground: V,
    shell: V,
    head: V,
    front: V,
    walk: Option<f32>,
    t: f32,
    down: bool,
    flash: bool,
    motion: Motion,
}

pub(super) const SPENT: [u32; 3] = [0x9b8999, 0x0b0913, 0x13141e];

impl Guardian {
    fn palette(&self) -> [u32; 3] {
        if self.down {
            return SPENT;
        }
        let metal = if self.flash { 0xffae6a } else { 0xffffff };
        let glow = if self.motion.warn {
            0xff8526
        } else if self.motion.active {
            0xff3824
        } else {
            0x5df5de
        };
        [metal, glow, 0xfff8c5]
    }

    fn gaze(&self, m: &mut Mesh) {
        let pose = self.motion;
        let aim = self.front.offset(pose.turn);
        let right = aim.cross(Y);
        let (s, c) = (pose.pitch + 0.036 * (self.t * 2.86).cos()
            - if self.down { 0.24 } else { 0. })
        .sin_cos();
        let facing = aim * c + Y * s;
        let up = right.cross(facing);
        let axes = [right, up, -facing];
        let head = self.head;
        let colour = self.palette();
        m.taper(self.shell, head, [1.03, 0.694], 16, 0x193340, 24.);
        m.draws.push(Draw::new("visor", head, axes, colour));
        let jaw = head - up * 0.245 + facing * 0.47;
        let (s, c) = (0.063 + pose.mouth + 0.04 * (self.t * 4.5).sin()).sin_cos();
        m.draws.push(Draw::new(
            "jaw",
            jaw,
            [right, up * c + facing * s, up * s - facing * c],
            colour,
        ));
        for side in [-1., 1.] {
            let axes = [right * side, up, -facing];
            let sway = right * (self.t * 3.2 + side * 0.4).sin() * 0.083
                + facing * (self.t * 2.18).sin() * 0.119;
            m.draws
                .push(Draw::new("cheek", head, axes, colour).flex(sway));
            let root = head + axes[0] * 0.67 + up * 0.56 + facing * 0.18;
            m.draws.push(
                Draw::new("antler", root, axes, colour).flex(sway + right * pose.turn * 0.34),
            );
        }
        if !self.down {
            let power = if pose.warn {
                0.776
            } else if pose.active {
                1.18
            } else {
                0.269
            };
            for s in [-1., 1.] {
                m.light(
                    head + facing * 1.134 + up * 0.252 + right * (s * 0.49),
                    2.4,
                    colour[1],
                    power,
                );
            }
        }
    }

    fn plates(&self, m: &mut Mesh) {
        let right = self.front.cross(Y);
        let colour = self.palette();
        let up =
            (Y + self.front * (0.031 * (self.t * 2.91).sin() - 0.101 * self.motion.rear)).unit();
        let back = right.cross(up);
        let axis = [right, up, back];
        let p = self.shell;
        let wave = (self.t * 2.44).sin();
        m.draws
            .push(Draw::new("shell", p, axis, colour).flex(right * 0.12 * wave));
        let seat = p + up * 1.54 + back * 0.19;
        let (s, c) = (0.033 * wave + self.motion.ring).sin_cos();
        m.draws.push(Draw::new(
            "bell",
            seat,
            [right * c - up * s, up * c + right * s, back],
            colour,
        ));
        m.draws
            .push(Draw::new("tail", p + back * 1.32, axis, colour).flex(
                right * (self.t * 2.19).cos() * 0.628 + Y * (0.172 * wave + self.motion.rear * 0.5),
            ));
        for side in [-1., 1.] {
            let r = right * side;
            let flag = p + r * 1.1 + up * 0.85 + back * 0.635;
            m.draws
                .push(Draw::new("standard", flag, [r, up, back], colour).flex(
                    right * (self.t * 2.8).sin() * 0.52 + Y * (self.t * 3.48 + side).cos() * 0.227,
                ));
        }
        if self.motion.crash {
            m.halo(
                seat + Y * 2.34,
                X,
                Z,
                1. + 0.154 * (self.t * 4.).sin(),
                0xff922b,
                GLOW,
            );
        }
        if self.flash && !self.down {
            m.light(self.head + self.front * 1.31, 3.2, 0xffba62, 1.19);
        }
    }

    fn legs(&self, m: &mut Mesh) {
        let right = self.front.cross(Y);
        let colours = self.palette();
        for s in [-1., 1.] {
            for row in [-1., 0., 1.] {
                let triplet = if row == 0. { s } else { -s };
                let (z, lift) = self.walk.map_or((0., 0.), |t| {
                    let (v, h) = t.sin_cos();
                    (v * triplet * 0.438, (h * triplet).max(0.) * 0.375)
                });
                let radial = (right * s + self.front * row * 0.77).unit();
                let start = self.shell + radial * 1.243 + self.front * row * 0.238 - Y * 0.335;
                let raised = if row == 1. {
                    self.motion.rear * 0.679
                } else {
                    0.
                };
                let toe = self.ground
                    + radial * 2.631
                    + self.front * (row * 0.393 + z)
                    + Y * (0.21 + lift + raised);
                let link = toe - start;
                let len = link.length();
                let along = link.unit();
                let bend = (Y - along * along.1).unit();
                let k = (len * len + 1.214 * 1.214 - 1.736 * 1.736) / (2. * len);
                let knee = start + along * k + bend * (1.214 * 1.214 - k * k).max(0.).sqrt();
                let axis = (knee - start).unit();
                let lateral = radial.cross(Y);
                let x = axis.cross(lateral).unit();
                m.draws.push(Draw::new(
                    "shoulder",
                    start,
                    [x, (knee - start) * (1. / 1.143), x.cross(axis)],
                    colours,
                ));
                let lower = (toe - knee).unit();
                let x = radial.cross(lower).unit();
                m.draws.push(Draw::new(
                    "shin",
                    knee,
                    [x, (toe - knee) * (1. / 1.718), x.cross(lower)],
                    colours,
                ));
                m.draws
                    .push(Draw::new("claw", toe, [lateral, Y, -radial], colours));
                if lift + raised < 0.14 {
                    m.feet.push((toe - Y * toe.1, 0.598));
                }
            }
        }
    }

    pub(super) fn build(&self, m: &mut Mesh) {
        m.feet.push((self.ground, 2.743));
        self.legs(m);
        self.plates(m);
        self.gaze(m);
    }
}

pub fn draw(m: &mut Mesh, hunt: &Hunt, tick: u32, flash: bool, pose: GuardianPose) {
    sample(hunt, tick, flash, pose).build(m);
}

pub(super) fn sample(hunt: &Hunt, tick: u32, flash: bool, pose: GuardianPose) -> Guardian {
    let boss = hunt.state().boss;
    let t = tick as f32 / 60.;
    let down = boss.hp == 0;
    let zones = hunt.zones(boss, tick);
    let motion = if let Some(c) = boss.cast
        && !down
    {
        let p = hunt.pattern(c.index);
        let mut motion = Motion::cue(
            p.kind,
            tick.saturating_sub(c.start),
            p.windup,
            p.active,
            p.recovery,
        );
        if pose != GuardianPose::default() {
            motion.turn += pose.turn_deg.to_radians();
            motion.pitch += pose.pitch_deg.to_radians();
            motion.ring += pose.bell_deg.to_radians();
            if pose.jaw_deg != 0. {
                motion.mouth = (motion.mouth + pose.jaw_deg.to_radians()).clamp(0., 0.95);
            }
            motion.rear = (motion.rear + pose.lift_percent / 100.).clamp(0., 1.);
        }
        motion
    } else {
        Motion::default()
    };
    let breathing = if down {
        -0.588
    } else {
        0.047 * (t * 2.91).sin()
    };
    let height = if down { 1.088 } else { units(zones.crown.at).1 };
    let head = units(zones.crown.at);
    Guardian {
        ground: units(boss.at),
        shell: units(zones.shell.at) + Y * breathing,
        head: V(head.0, height, head.2),
        front: aim(boss.aim),
        walk: (boss.cast.is_none() && !down).then_some(t * 5.18),
        t,
        down,
        flash,
        motion,
    }
}

pub fn study(id: usize, m: &mut Mesh) {
    let motion = match id {
        1 => Motion::cue(Pattern::Ripple, 56, 91, 32, 38),
        3 => Motion::cue(Pattern::Crash, 74, 76, 15, 62),
        _ => Motion::default(),
    };
    let front = (-Z).offset([0.54, -0.15, -2.32, -0.62][id]);
    Guardian {
        ground: V::default(),
        shell: Y * 1.665,
        head: Y * 2.38 + front * 1.988,
        front,
        t: 0.62,
        walk: (id == 2).then_some(0.67),
        down: false,
        flash: false,
        motion,
    }
    .build(m);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn different_cues_share_the_active_and_recovery_boundaries() {
        for kind in [Pattern::Sweep, Pattern::Crash, Pattern::Ripple] {
            for (wind, active, rest) in [(1, 2, 1), (76, 15, 62), (600, 120, 600)] {
                let duration = u32::from(wind + active + rest);
                for t in 0..duration {
                    let motion = Motion::cue(kind, t, wind, active, rest);
                    assert_eq!(motion.warn, t < u32::from(wind));
                    assert_eq!(
                        motion.active,
                        t >= u32::from(wind) && t < u32::from(wind + active)
                    );
                    assert_eq!(motion.crash, motion.warn && kind == Pattern::Crash);
                    assert!((0.0..=1.).contains(&motion.rear));
                    if kind == Pattern::Crash && t == u32::from(wind) {
                        assert_eq!(motion.rear, 1.);
                    }
                    for f in [motion.pitch, motion.turn, motion.mouth, motion.ring] {
                        assert!(f.is_finite() && f.abs() < 1.);
                    }
                }
            }
        }
    }
}
