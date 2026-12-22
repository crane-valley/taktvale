//! Visual follow-through for the recorded strike path and accepted body hits.
use super::{aim, models::Effect, units};
use crate::{
    actors::{Effort, Walker},
    math::*,
};
use serde::{Deserialize, Serialize};
use taktvale_action::hunt::{Check, Hunt, Member, Pattern, Zone};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub attack_percent: u8,
    pub reaction_percent: u8,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            attack_percent: 100,
            reaction_percent: 100,
        }
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn rise_fall(t: f32, peak: f32, end: f32) -> f32 {
    ease(t / peak) * (1. - ease((t - peak) / (end - peak)))
}

fn horizontal(v: V, fallback: V) -> V {
    let xz = V(v.0, 0., v.2);
    if xz.length() < 0.0001 {
        fallback
    } else {
        xz.unit()
    }
}

/// Keep the direction at impact even when the target turns or the cast expires.
pub(super) fn impulse(h: &Hunt, tick: u32, check: &Check) -> V {
    if check.candidate.zone != Zone::Body {
        return V::default();
    }
    let boss = h.state().boss;
    let feet = h.state().members[check.candidate.target as usize]
        .body
        .feet()
        .world();
    let away = horizontal(units(feet) - units(boss.at), aim(boss.aim));
    if let Some(cast) = boss.cast {
        match h.pattern(cast.index).kind {
            Pattern::Sweep => {
                let at = |t| h.hazard(boss, t, feet).map(|p| units(p.volume.at));
                let center = units(check.weapon.at);
                let velocity =
                    at(tick + 1).unwrap_or(center) - at(tick.saturating_sub(1)).unwrap_or(center);
                horizontal(velocity, away).blend(away, 0.32).unit()
            }
            Pattern::Crash => (away * 0.48 - Y).unit(),
            Pattern::Ripple => away,
        }
    } else {
        away
    }
}

pub(super) fn perform(
    style: Style,
    h: &Hunt,
    slot: usize,
    swing_tick: u32,
    effects: &[Effect],
    pose: &mut Walker,
) -> Effort {
    let m = &h.state().members[slot];
    let tick = h.state().tick.saturating_sub(1);
    let mut out = Effort::default();
    if style.attack_percent != 0 && m.swing.is_some() {
        strike(
            h,
            m,
            swing_tick,
            pose,
            &mut out,
            f32::from(style.attack_percent.min(100)) * 0.01,
        );
    }
    if style.reaction_percent != 0
        && let Some(hit) = effects.iter().rev().find(|v| v.target == slot as u8)
        && let Some(age) = tick.checked_sub(hit.tick)
        && age < 19
    {
        let strength = f32::from(style.reaction_percent.min(100))
            * 0.01
            * if m.hp == 0 { 0.48 } else { 1. }
            * (f32::from(hit.damage) / 24.).sqrt().clamp(0.6, 1.12);
        react(&mut out, pose, hit.push, age as f32, strength);
    }
    out
}

fn react(out: &mut Effort, pose: &Walker, push: V, age: f32, strength: f32) {
    let f = (-Z).offset(pose.yaw);
    let side = X.offset(pose.yaw);
    let lateral = push.dot(side);
    let away = horizontal(push, -f);
    let drive = strength * (1. - 0.85 * pose.swing);
    let compress = drive * rise_fall(age + 1., 3., 12.);
    let arc = drive * rise_fall(age + 1., 5., 14.);
    let trail = drive * rise_fall(age + 0.4, 6., 15.);
    let settle = drive * rise_fall((age - 8.).max(0.), 5., 11.);
    let drop = (-push.1).max(0.);
    out.hips = out.hips + (away * 0.081 - Y * (0.116 + drop * 0.046)) * compress;
    out.lean = out.lean + away * (0.49 * arc - 0.103 * settle) + f * (drop * 0.64 * arc);
    out.twist -= lateral * (0.42 * arc - 0.083 * settle);
    out.nod = out.nod + (away * 0.51 + f * (drop * 0.76)) * trail - away * (0.145 * settle);
    out.gaze -= lateral * (0.38 * trail - 0.14 * settle);
    out.brace = out.brace + (Y * 0.37 - away * 0.23 - side * 0.16) * arc;
    out.drag = out.drag + (Y * 0.18 - away * 0.235) * (arc - 0.7 * settle);
}

fn strike(h: &Hunt, member: &Member, tick: u32, pose: &mut Walker, out: &mut Effort, mix: f32) {
    let a = member.swing.unwrap();
    let weapon = h.weapon(a.heavy);
    let open = a.start + u32::from(weapon.windup);
    let close = open + weapon.path.len() as u32;
    let f = aim(a.aim);
    let right = f.cross(Y);
    let p = pose.feet;
    let wind = (tick.saturating_sub(a.start) as f32 / f32::from(weapon.windup)).min(1.);
    let stroke = (tick.saturating_sub(open) as f32 / (weapon.path.len() - 1).max(1) as f32).min(1.);
    let recover = (tick.saturating_sub(close) as f32 / f32::from(weapon.recovery)).min(1.);
    let load = ease(wind / 0.69) * (1. - ease((wind - 0.69) / 0.31));
    let drive = ease((wind - 0.6) / 0.4) * (1. - ease(recover));
    let hold = ease(wind / 0.85) * (1. - ease(recover));
    let heavy = if a.heavy { 1. } else { 0.7 };
    let strength = heavy * mix;
    // Sample the edited path itself. Never offset an active blade.
    let at = tick.clamp(open, close - 1);
    let tip = units(h.blade(member, at).unwrap().volume.at);
    let heading = (tip - p).dot(right);
    let pitch = (tip.1 - p.1 - 1.25).clamp(-1., 1.5);
    if tick < open {
        let coil = p
            + right * (heading * 0.74).clamp(-1.05, 1.05)
            + f * 0.57
            + Y * if a.heavy { 2.08 } else { 1.22 };
        let aim = coil.blend(tip, ease((wind - 0.56) / 0.44));
        pose.blade_tip = pose.blade_tip.map(|old| old.blend(aim, mix));
    } else if tick >= close {
        let follow = p + f * 1.13 + right * (heading * 0.79 + 0.23) + Y * (1.04 + pitch * 0.39);
        let aim = tip.blend(follow, ease(recover / 0.72));
        pose.blade_tip = pose.blade_tip.map(|old| old.blend(aim, mix));
    }
    pose.swing += (hold - pose.swing) * mix;
    out.relax_blade = mix * (1. - ease(wind / 0.63) * (1. - ease((recover - 0.21) / 0.79)));
    let turn = (-heading * 0.49).clamp(-0.56, 0.68);
    let finish = ease((stroke - 0.61) / 0.39) * drive;
    let low = (-pitch * 0.9).max(0.) * drive;
    let high = pitch.max(0.) * drive;
    let step = ease((wind - 0.47) / 0.48);
    let plant = step * (1. - ease((recover - 0.37) / 0.63));
    let lift = rise_fall(step, 0.43, 1.) + rise_fall((recover - 0.37).max(0.), 0.26, 0.63);
    if !pose.air {
        out.lead = (f * (plant * 0.166) + Y * (lift * 0.097) - right * (plant * 0.035)) * strength;
    }
    out.hips = (f * (0.109 * drive - 0.078 * load) + right * (0.044 * load - 0.028 * drive)
        - Y * (0.081 * load + 0.057 * drive + 0.048 * low - 0.022 * high))
        * strength;
    out.lean = (f * (-0.33 * load + 0.123 * drive - 0.214 * high + 0.202 * low)
        - right * (0.115 * load + 0.061 * finish))
        * strength;
    out.twist = (0.27 + turn) * hold * mix + (0.147 * load - 0.118 * finish) * strength;
    out.nod = f * (0.056 * hold + 0.094 * low - 0.163 * high) * strength;
    out.gaze = (turn * 0.49 * hold - 0.17 * finish) * strength;
    out.brace = (Y * (0.26 * hold + 0.084 * load) + f * (0.18 * load - 0.38 * drive)
        - right * (0.083 * hold))
        * strength;
    out.drag = (Y * (0.099 * drive) - f * (0.121 * drive) + right * (0.19 * load - 0.24 * finish))
        * strength;
}
