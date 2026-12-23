//! Rebuild the support pose from the last free step before standing.
//! The fight still owns the down interval, home position and first live input.
use super::binding::{COUNT, HEAD, LEFT, RIGHT, SABRE, TORSO};
use crate::dynamics::{Frame, Spin, Vec3};
use Vec3 as P;

pub(super) const TICKS: u32 = 144;
const WALK: f64 = 68.;
const FINISH: f64 = 138.;

fn mix(a: P, b: P, t: f64) -> P {
    a + (b - a) * t
}

fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn floor(p: P) -> P {
    P(p.0, 0., p.2)
}

fn face(front: P, fallback: P) -> P {
    let p = floor(front);
    if p.length() < 1e-6 {
        fallback
    } else {
        p.unit()
    }
}

fn axes(x: P, y: P) -> Spin {
    Spin::axes(x, y)
        .or_else(|| Spin::axes(P::Z, y))
        .unwrap_or_default()
}

fn blend(a: Spin, b: Spin, t: f64) -> Spin {
    Spin::from_turn((b * a.inverse()).turn() * t) * a
}

fn raised(mut v: P, y: f64) -> P {
    v.1 = v.1.max(y);
    v
}

fn swing(from: P, to: P) -> Spin {
    let axis = from.cross(to);
    if axis.length() < 1e-9 && from.dot(to) < 0. {
        let tangent = if from.1.abs() < 0.8 { P::Y } else { P::X };
        return Spin::from_turn(from.cross(tangent).unit() * std::f64::consts::PI);
    }
    Spin::from_turn(axis.unit() * axis.length().atan2(from.dot(to)))
}

// Transport last tick's tangent onto the new axis, then unwind at a
// bounded rate. Both pole and twist remain continuous across a half turn.
fn steer(axis: P, old: P, goal: P, limit: f64) -> P {
    if old.length() < 1e-7 {
        if goal.length() > 1e-7 {
            return goal.unit();
        }
        let seed = if axis.1.abs() < 0.8 { P::Y } else { P::X };
        return axis.cross(seed).unit();
    }
    if goal.length() < 1e-7 {
        return old.unit();
    }
    let angle = axis
        .dot(old.cross(goal))
        .atan2(old.dot(goal))
        .clamp(-limit, limit);
    Spin::from_turn(axis * angle).apply(old.unit())
}

struct Chain {
    bones: [usize; 2],
    lengths: [f64; 2],
    root: P,
    goal: P,
    pole: P,
}

impl Chain {
    fn solve(self, previous: &[Frame; COUNT], pose: &mut [Frame; COUNT], right: P, t: f64) -> P {
        let [first, second] = self.bones;
        let [a, b] = self.lengths;
        let origin = self.root;
        let delta = self.goal - origin;
        let d = delta.length().clamp((a - b).abs() + 0.002, a + b - 0.001);
        let along = if delta.length() > 1e-7 {
            delta.unit()
        } else {
            -P::Y
        };
        let proj = (a * a - b * b + d * d) / (2. * d);
        let reach = (a * a - proj * proj).max(0.).sqrt();
        let cross = |p: P| p - along * p.dot(along);
        let up = cross(P::Y);
        let base = origin + along * proj;
        let previous_link = previous[first].rotation.apply(-P::Y) * a;
        let previous_tip = previous_link + previous[second].rotation.apply(-P::Y) * b;
        let turn = swing(previous_tip.unit(), along);
        let old = cross(turn.apply(previous_link));
        let goal = cross(self.pole);
        let mut bend = steer(along, old, goal, 0.19);
        // The two possible elbow directions meet near a straight limb. Bias
        // the bend toward the floor tangent instead of switching branches.
        if base.1 + reach * bend.1 < 0.102 && up.length() > 1e-5 && reach > 0. {
            let k = ((0.102 - base.1) / (reach * up.length())).clamp(-1., 1.);
            let sideways = along.cross(up).unit();
            bend = up.unit() * k + sideways * (1. - k * k).sqrt().copysign(bend.dot(sideways));
        }
        let knee = base + bend * reach;
        let end = origin + along * d;
        let mut point = origin;
        for (j, length, line) in [(first, a, origin - knee), (second, b, knee - end)] {
            let y = line.unit();
            let q = previous[j].rotation;
            let ref_x = (swing(q.apply(P::Y), y) * q).apply(P::X);
            let target = right - y * y.dot(right);
            let x = steer(y, ref_x, target, 0.16 * t);
            let rotation = axes(x, y);
            pose[j] = Frame {
                at: point,
                rotation,
            };
            point = point - rotation.apply(P::Y * length);
        }
        point
    }
}

pub(super) struct Rise {
    source: [Frame; COUNT],
    origin: P,
    home: P,
    forward: P,
    support: f64,
    heading: Spin,
    face_up: bool,
    steps: u32,
    pub age: u32,
    pub focus: P,
    pub boots: [Spin; 2],
    pub hands: [Spin; 2],
}

impl Rise {
    pub fn start(source: [Frame; COUNT], home: P, facing: P, guardian: P) -> Self {
        let origin = floor(source[TORSO].at);
        let forward = face(facing, -P::Z);
        let right = forward.cross(P::Y);
        let support = (source[HEAD].at - origin).dot(right).signum();
        let face_up = source[TORSO].rotation.apply(-P::Z).1 > 0.;
        let path = home - origin;
        let distance = path.length();
        let t = ((guardian - origin).dot(path) / path.dot(path).max(1e-9)).clamp(0., 1.);
        // A long return or one through the guardian is a genuine relocation.
        // Rise in place and leave that transfer to the host's spawn event.
        let walk = distance > 0.05
            && distance <= 3.6
            && (floor(guardian) - origin - path * t).length() > 2.8;
        let steps = if walk {
            1 + (distance / 0.42).ceil() as u32
        } else {
            0
        };
        Self {
            source,
            origin,
            home,
            forward,
            support,
            heading: axes(right, P::Y),
            face_up,
            steps,
            age: 0,
            focus: origin,
            boots: [Spin::default(); 2],
            hands: [Spin::default(); 2],
        }
    }

    pub fn label(&self) -> &'static str {
        match self.age {
            0..=22 => {
                if self.face_up {
                    "roll"
                } else {
                    "brace"
                }
            }
            23..=46 => "kneel",
            47..=67 => "rise",
            68..=137 if self.steps > 0 => "step",
            _ => "ready",
        }
    }

    pub fn phase(&self) -> f64 {
        smooth(f64::from(self.age) / 24.)
    }

    pub fn solve(
        &mut self,
        remaining: u32,
        guardian: P,
        previous: &[Frame; COUNT],
    ) -> [Frame; COUNT] {
        self.age = TICKS.saturating_sub(remaining);
        let age = f64::from(self.age);
        let ease = |a: f64, b: f64| smooth((age - a) / (b - a));
        let reach = ease(0., 24.);
        let kneel = ease(19., 46.);
        let rise = ease(42., 73.);
        let ready = ease(FINISH - 7., f64::from(TICKS));
        let steps = f64::from(self.steps);
        let phase = ((age - WALK) / (FINISH - WALK)).clamp(0., 1.) * steps;
        let advance = if self.steps > 0 {
            ((phase - 0.5) / (steps - 1.).max(1.)).clamp(0., 1.)
        } else {
            0.
        };
        let path = self.home - self.origin;
        self.focus = self.origin + path * advance;
        let [wave, bob] = if self.steps > 0 {
            let x = phase * std::f64::consts::PI;
            [x.sin(), x.sin().powi(2)]
        } else {
            [0., 0.]
        };
        let aim = face(guardian - self.focus, self.forward);
        // Turn from the preceding frame to avoid a wrap at the back of the
        // actor when the guardian crosses the initial heading.
        let target = axes(aim.cross(P::Y), P::Y);
        let prev = smooth((age - 1. - 35.) / 62.);
        let fraction = if prev >= 1. {
            1.
        } else {
            (ease(35., 97.) - prev) / (1. - prev)
        };
        let change = (target * self.heading.inverse()).turn();
        let yaw =
            Spin::from_turn(change * fraction.min(0.14 / change.length().max(1e-9))) * self.heading;
        self.heading = yaw;
        let front = yaw.apply(-P::Z);
        let right = yaw.apply(P::X);
        let side = self.support;
        let lateral = right * side;
        let roll = if self.face_up { -0.36 } else { 0.82 };
        let bend = (roll * (1. - kneel) + 0.92 * kneel) * (1. - rise)
            + (0.16 + 0.12 * bob) * rise * (1. - ready)
            + 0.039 * ready;
        let up = P::Y + front * bend + lateral * (1.1 * (1. - kneel) + 0.25 * kneel) * (1. - rise);
        let lean = axes(right, up);
        let shift = lateral * (-0.07 + 0.105 * kneel) * (1. - rise) - right * (wave * 0.044);
        let height = 0.184 + 0.185 * kneel + 0.407 * rise - 0.046 * bob + 0.028 * ready;
        let sit = self.focus + P::Y * height + shift - front * (0.074 * (1. - rise));
        let mut pose = self.source;
        let body = self.source[TORSO].mix(
            Frame {
                at: sit,
                rotation: lean,
            },
            reach,
        );
        pose[TORSO] = body;
        let look = axes(
            right,
            P::Y + front * (0.057 + 0.46 * (1. - rise)) + lateral * (0.24 * (1. - kneel)),
        );
        pose[HEAD] = Frame {
            at: body.point(P(0., 0.677, -0.031)),
            rotation: blend(self.source[HEAD].rotation, look, ease(0., 26.)),
        };
        let mut grip = P::ZERO;
        for (index, arm) in [LEFT, RIGHT].into_iter().enumerate() {
            let sign = if index == 0 { -1. } else { 1. };
            let outer = right * sign;
            let hip = body.point(P(0.116 * sign, 0., 0.));
            let stride = self.stride(index, phase);
            let step = self.origin + path * stride.0;
            let foot = step
                + outer * (0.139 + 0.123 * (1. - rise))
                + front * (-sign * (0.039 + 0.25 * (1. - rise)))
                + P::Y * (0.119 + stride.1 * 0.12);
            let toe = self.source[arm + 2].point(-P::Y * 0.354);
            let tucked = self.origin
                + front * (if index == 0 { 0.47 } else { 0.09 })
                + outer * 0.32
                + P::Y * 0.14;
            let draw = mix(tucked, foot, ease(17., 46.));
            let goal = mix(toe, draw, ease(0., 26.)) + P::Y * (reach * (1. - reach) * 0.34);
            Chain {
                bones: [arm + 3, arm + 2],
                lengths: [0.354, 0.354],
                root: hip,
                goal,
                pole: front + outer * (0.24 + 0.62 * (1. - rise)) + P::Y * 0.37,
            }
            .solve(previous, &mut pose, right, reach);
            let boot = yaw * Spin::from_turn(P::Y * (-sign * (0.107 + 0.25 * (1. - rise))));
            self.boots[index] = blend(self.source[arm + 2].rotation, boot, reach);

            let shoulder = body.point(P(sign * 0.234, 0.42, 0.));
            let point = self.source[arm + 1].point(-P::Y * 0.244);
            let planted = self.origin + outer * 0.43 + front * 0.16 + P::Y * 0.095;
            let free = shoulder + outer * 0.12 + front * 0.32 - P::Y * 0.255;
            let push = if sign == side { planted } else { free };
            let swing = shoulder + outer * 0.117 + front * (0.154 - 0.122 * wave * sign)
                - P::Y * (0.427 - 0.061 * bob);
            let hand = mix(push, mix(free, swing, rise), ease(27., 47.));
            let mut goal = mix(point, hand, ease(0., 23.));
            if index == 1 && sign != side {
                // The sword hand must clear the folded knee before crossing it.
                let lift = ease(0., 18.) * (1. - ease(26., 49.));
                goal = goal + (outer * 0.265 + P::Y * 0.43 - front * 0.2) * lift;
            }
            let goal = raised(goal, 0.095);
            grip = Chain {
                bones: [arm, arm + 1],
                lengths: [0.265, 0.244],
                root: shoulder,
                goal,
                pole: outer * 0.52 - front * 0.86 - P::Y * 0.2,
            }
            .solve(previous, &mut pose, right, ease(0., 23.));
            self.hands[index] = blend(self.source[arm + 1].rotation, yaw, reach);
        }
        pose[SABRE] = self.sabre(grip, front, right, rise, previous[SABRE].rotation);
        pose
    }

    fn sabre(&self, grip: P, front: P, right: P, rise: f64, old: Spin) -> Frame {
        let ease = |a: f64, b: f64| smooth((f64::from(self.age) - a) / (b - a));
        let blade =
            front * (0.36 + 0.26 * rise) + right * (0.85 - 0.40 * rise) - P::Y * (0.45 * rise);
        let guard = axes(right * 0.61 + P::Y * 0.79, blade);
        // Sweep away from the fallen body first. A direct half turn can
        // otherwise take a trailing blade straight through the wearer's chest.
        let relative = self.source[SABRE].at - self.source[TORSO].at;
        let out = (right * 0.62 + front * relative.dot(front) + P::Y * 0.12).unit();
        let mut edge = self.source[SABRE].rotation.apply(P::Y);
        for (direction, t) in [(out, ease(0., 22.)), (guard.apply(P::Y), ease(20., 54.))] {
            edge = Spin::from_turn(swing(edge, direction).turn() * t).apply(edge);
        }
        let floor_limit = ((0.055 - grip.1) / 0.975).clamp(-1., 1.);
        let hilt_limit = ((grip.1 - 0.06) / 0.24).clamp(floor_limit, 1.);
        let height = edge.1.clamp(floor_limit, hilt_limit);
        if edge.1 != height {
            edge = face(edge, right) * (1. - height * height).sqrt() + P::Y * height;
        }
        let tangent = (swing(old.apply(P::Y), edge) * old).apply(P::X);
        let goal = guard.apply(P::X);
        let x = steer(
            edge,
            tangent,
            goal - edge * edge.dot(goal),
            0.16 * ease(15., 46.),
        );
        Frame {
            at: grip,
            rotation: axes(x, edge),
        }
    }

    // Every other stride keeps one boot fixed while the body passes above it.
    fn stride(&self, index: usize, phase: f64) -> (f64, f64) {
        if self.steps == 0 {
            return (0., 0.);
        }
        let mut distance = 0.;
        let mut lift = 0.;
        for i in (index as u32..self.steps).step_by(2) {
            // Leave both soles planted across a fractional tick boundary.
            let u = ((phase - f64::from(i) - 0.075) / 0.85).clamp(0., 1.);
            if u == 0. {
                break;
            }
            let end = (f64::from(i + 1) / f64::from(self.steps - 1)).min(1.);
            distance += (end - distance) * smooth(u);
            lift = 4. * u * (1. - u);
        }
        (distance, lift)
    }
}
