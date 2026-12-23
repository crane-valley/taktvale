use super::{
    steps::{Step, angle},
    *,
};
use crate::{
    actors::{Reach, guide_arm, joint, segment},
    rig::Draw,
};

#[derive(Default, Clone, Copy)]
pub(super) struct Task {
    pub yaw: f32,
    kind: Option<Kind>,
    target: V,
    pub weight: f32,
    pub low: f32,
    crouch: f32,
    lift: f32,
    stow: f32,
    strike: f32,
    pub rebound: f32,
    pub warm: f32,
}

impl Task {
    pub fn new(
        trip: &Trip<'_>,
        history: &Pickups,
        slot: usize,
        action: Option<&Action>,
        style: Option<Style>,
        pose: &Walker,
    ) -> Self {
        let game = trip.game();
        let state = game.state();
        let mut task = Self {
            yaw: history.steps[slot].facing(pose),
            ..Self::default()
        };
        if action.is_none() && state.camp.fire && history.steps[slot].speed < 0.96 {
            let fire = trip.chart.cell(game.mission().land.landmark(Kind::Hearth));
            let d = fire - pose.feet;
            let near = ease((2.35 - d.0.hypot(d.2)) / 0.89);
            let step = &history.steps[slot];
            let still = ease((step.still as f32 - 3.) / 21.);
            task.warm = near * still * (1. - step.speed);
            if task.warm > 0.
                && history.work[slot]
                    .is_none_or(|job| state.tick.saturating_sub(job.boundary) >= 24)
            {
                task.kind = Some(Kind::Hearth);
                task.weight = task.warm;
                task.low = task.warm * 0.215;
                task.crouch = task.low * 0.25;
                task.yaw = angle(task.yaw, (-d.0).atan2(-d.2), task.warm);
                task.rebound = pose.time.mul_add(5.1, slot as f32).sin() * 0.075;
                return task;
            }
        }
        let (anchor, orient) = if let (Some(a), Some(s)) = (action, style) {
            task.weight = a.weight;
            task.lift = a.lift;
            task.stow = a.stow;
            task.low = a.weight * (1. - a.lift);
            task.crouch = task.low * s.crouch_m;
            (a.contact, task.low)
        } else if let Some(job) = history.work[slot]
            && let Some(age) = state.tick.checked_sub(job.boundary)
            && age < 24
        {
            let t = age as f32;
            task.weight = 1. - ease((t - 6.) / 18.);
            task.strike = 1. - 0.44 * ease(t / 8.);
            let rhythm = (pose.time * 5.1 + slot as f32).sin() * 0.075;
            task.rebound = (t * 0.18).sin() * task.weight * (1. - task.warm) + rhythm * task.warm;
            task.low = task.weight * (1. - ease(t / 12.)) + 0.215 * task.warm;
            task.weight = task.weight.max(task.warm);
            (job, (1. - ease(t / 14.)).max(task.warm))
        } else if let Some(site) = game.next_site(slot) {
            let p = &game.mission().land.sites[site];
            let forge = matches!(p.kind, Kind::Forge) && !state.camp.gear;
            let hearth = matches!(p.kind, Kind::Hearth) && !state.camp.fire;
            if !forge && !hearth {
                return task;
            }
            let delta = trip.chart.cell(p.at) - pose.feet;
            let distance = delta.0.hypot(delta.2);
            task.weight = ease((3.6 - distance) / 1.68);
            if task.weight == 0. {
                return task;
            }
            // A route can assign the same forge to several couriers. Keep a
            // single wind-up, then let the actual receipt select the striker.
            if forge
                && state.team.iter().enumerate().any(|(i, other)| {
                    if i == slot || game.next_site(i) != Some(site) {
                        return false;
                    }
                    let d = trip.chart.cell(p.at) - trip.chart.feet(other.at);
                    (d.0.hypot(d.2), i) < (distance, slot)
                })
            {
                return Self {
                    yaw: task.yaw,
                    ..Self::default()
                };
            }
            task.strike = 0.89 * ease((1.86 - distance) / 0.965);
            task.low = task.weight
                * if forge {
                    task.strike
                } else {
                    ease((2.05 - distance) / 1.12)
                };
            (
                Contact {
                    at: state.team[slot].at,
                    site,
                    boundary: state.tick,
                },
                task.weight,
            )
        } else {
            return task;
        };
        let site = &game.mission().land.sites[anchor.site];
        task.target = trip.chart.cell(site.at);
        task.kind = Some(site.kind);
        task.crouch = match site.kind {
            Kind::Forge => task.low * 0.125,
            Kind::Hearth => task.low * 0.238,
            _ => task.crouch,
        };
        let delta = task.target - trip.chart.feet(anchor.at);
        if delta.0.hypot(delta.2) > 0.04 {
            task.yaw = angle(task.yaw, (-delta.0).atan2(-delta.2), orient);
        }
        task
    }

    fn hammer(&self, front: V, right: V) -> [V; 3] {
        let theta = -0.46 + 2.17 * self.strike;
        let along =
            (Y * theta.cos() + front * theta.sin() + right * (0.37 - 0.62 * self.strike)).unit();
        let z = right.cross(along).unit();
        [along.cross(z), along, z]
    }

    fn grasp(&self, shoulder: V, free: V, feet: V, side: f32) -> V {
        let front = (-Z).offset(self.yaw);
        let right = X.offset(self.yaw);
        let flank = right * side;
        let Some(kind) = self.kind else {
            return free;
        };
        let desired = match kind {
            Kind::Forge if side > 0. => {
                let [_, shaft, cap] = self.hammer(front, right);
                let windup = shoulder + right * 0.216 + front * 0.279 + Y * 0.294;
                let impact = self.target + Y * 0.638 + cap * 0.202 - shaft * 0.421;
                windup.blend(impact, self.strike)
            }
            Kind::Forge => shoulder + front * 0.347 - right * 0.056 - Y * 0.281,
            Kind::Hearth => {
                let light = feet
                    + Y * (0.646 + 0.426 * self.rebound)
                    + front * 0.788
                    + flank * (0.123 + 0.193 * self.rebound);
                let cup = feet
                    + Y * (1.038 + 0.585 * self.rebound + 0.39 * side * self.rebound)
                    + front * (0.491 + 0.664 * self.rebound)
                    + flank * (0.136 + 0.61 * self.rebound);
                light.blend(cup, self.warm)
            }
            Kind::Timber | Kind::Stone | Kind::Berries if side < 0. || kind == Kind::Timber => {
                let height = match kind {
                    Kind::Timber => 0.66,
                    Kind::Stone => 0.83,
                    _ => 0.924,
                };
                let floor = feet
                    + Y * (height + (self.target.1 - feet.1).clamp(-0.17, 0.17))
                    + front * 0.81
                    + flank * 0.178;
                let carry = feet + Y * 1.012 + front * 0.504 + flank * 0.19;
                let hip = feet + Y * 0.857 + front * 0.263 + flank * 0.27;
                floor.blend(carry, self.lift).blend(hip, self.stow)
            }
            _ => shoulder + flank * 0.204 - front * 0.281 - Y * 0.298,
        };
        guide_arm(
            shoulder,
            free,
            &Reach {
                toward: desired,
                weight: self.weight,
                lean: 0.,
            },
        )
    }
}

pub(super) struct Courier<'a> {
    pub trip: &'a Trip<'a>,
    pub step: &'a Step,
    pub slot: usize,
    pub task: Task,
}

impl Courier<'_> {
    pub fn pose(&self, m: &mut Mesh, source: &Walker) -> [V; 2] {
        let task = self.task;
        let walker = Walker {
            yaw: task.yaw,
            ..*source
        };
        let p = walker.feet;
        let right = X.offset(task.yaw);
        let front = (-Z).offset(task.yaw);
        let swing = self.step.cycle();
        let drive = self.step.speed * (1. - 0.82 * task.low);
        let sway = swing.sin() * drive;
        let spring = -(swing * 2.).cos() * drive;
        let breath = (source.time * 2.9 + self.slot as f32 * 2.2).sin();
        let bounce = 0.009 * breath + 0.047 * spring - 0.022 * drive;
        let hips = p
            + Y * (0.808 + bounce - task.crouch)
            + right * ((swing.cos() * 0.035) * drive + self.step.turn * 0.079)
            - front * (task.low * 0.047);
        let lean = 0.052 + 0.213 * drive + task.low * 0.476 + 0.058 * task.rebound;
        let up = (Y + front * lean + right * (0.40 * self.step.turn - 0.026 * sway)).unit();
        let twist = 0.24 * sway
            + if task.kind == Some(Kind::Forge) {
                (0.31 - 0.73 * task.strike) * task.weight
            } else {
                0.
            };
        let back = right.offset(twist).cross(up).unit();
        let body = [up.cross(back), up, back];
        let shades = costume::dyes(self.slot, source.cloak);
        m.feet.push((p, 0.64));
        m.draws.push(Draw::new("tunic", hips, body, shades));
        self.outfit(m, &walker, hips, body, shades);
        let mut hands = [V::default(); 2];
        for (i, side) in [-1., 1.].into_iter().enumerate() {
            let phase = if i == 0 {
                swing
            } else {
                swing + std::f32::consts::PI
            };
            let hip = hips + right * (side * 0.116);
            let (ankle, foot) = self.step.boot(self.trip, self.slot, i, &walker, task.low);
            let knee = joint(hip, ankle, [0.361, 0.35], front + right * side * 0.267);
            let shoulder = hips + up * 0.42 + body[0] * (side * 0.234);
            let pump = (phase - 0.31).sin() * drive;
            let free = shoulder
                + right * side * (0.104 + 0.014 * drive - 0.103 * pump)
                + front * (0.131 + 0.256 * pump)
                - Y * (0.425 - 0.168 * drive - 0.149 * pump - 0.024 * breath);
            let hand = task.grasp(shoulder, free, p, side);
            let elbow = joint(
                shoulder,
                hand,
                [0.274, 0.243],
                right * (side * 0.45) - front * 0.693 - Y * 0.326,
            );
            hands[i] = hand;
            for (name, a, b, len) in [
                ("trouser", hip, knee, 0.348),
                ("greave", knee, ankle, 0.338),
                ("sleeve", shoulder, elbow, 0.253),
                ("gauntlet", elbow, hand, 0.235),
            ] {
                m.draws
                    .push(Draw::new(name, a, segment(a, b, len, right, side), shades));
            }
            m.draws.push(Draw::new("boot", ankle, foot, shades));
            let palm = right.offset((0.58 + task.rebound) * task.warm * side);
            m.draws.push(Draw::new(
                "glove",
                hand,
                [palm * side, Y, palm.cross(Y)],
                shades,
            ));
        }
        if task.kind == Some(Kind::Forge) && task.weight > 0.016 {
            let scale = ease((task.weight * 2.35).min(1.)).max(0.015);
            m.draws.push(Draw::new(
                "mallet",
                hands[1],
                task.hammer(front, right).map(|v| v * scale),
                shades,
            ));
        }
        hands
    }
}
