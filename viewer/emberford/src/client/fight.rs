mod beast;
mod kinetics;
mod streak;
mod tells;

use crate::client::{
    actors::{self, Walker},
    math::*,
    mesh::*,
    particles::CONTACT_TICKS,
    wind::Gust,
};
use taktvale_expedition::hunt::{
    self, ADVERSARY, Aim, Check, Decision, Hunt, Pattern, Sphere, Zone,
};
use taktvale_space::Point;

pub const COATS: [u32; 4] = [0xfe582e, 0x4696df, 0x51bd81, 0xb66ade];
pub const TINT: [u32; 4] = [0xff9974, 0x76d0ff, 0x7af3a1, 0xdcadff];
const DANGER: u32 = 0xff552a;
const AMBER: u32 = 0xffca58;

pub fn units(p: Point) -> V {
    metres(p, [0; 3])
}

fn aim(d: Aim) -> V {
    V(d[0] as f32, 0., d[1] as f32).unit()
}

pub struct Effect {
    pub tick: u32,
    pub at: V,
    pub damage: u16,
    pub target: u8,
    pub colour: u32,
    contact: streak::Contact,
    push: V,
}

impl Effect {
    fn new(h: &Hunt, tick: u32, check: &Check) -> Self {
        let hit = check.candidate;
        let s = h.state();
        let feet = |slot: u8| units(s.members[usize::from(slot)].body.feet().world());
        let zones = h.zones(s.boss, tick);
        let (at, colour) = match hit.zone {
            Zone::Crown => (units(zones.crown.at) + Y * 0.92, AMBER),
            Zone::Shell => {
                let p = units(zones.shell.at);
                let out = (feet(hit.attacker) - p).unit();
                (p + out * 1.85 + Y * 0.56, TINT[usize::from(hit.attacker)])
            }
            Zone::Body => (feet(hit.target) + Y * 1.64, DANGER),
        };
        Self {
            tick,
            at,
            damage: hit.damage,
            target: hit.target,
            colour,
            contact: streak::Contact::new(check),
            push: kinetics::impulse(h, tick, check),
        }
    }
}

#[derive(Default)]
pub struct Encounter {
    stride: [f32; 4],
    trails: [streak::Trail; 4],
    pub effects: Vec<Effect>,
}

impl Encounter {
    pub fn advance(&mut self, before: &hunt::State, h: &Hunt, checks: &[Check]) {
        let s = h.state();
        let tick = s.tick.saturating_sub(1);
        for (i, member) in s.members.iter().enumerate() {
            let [from, to] = [&before.members[i], member].map(|m| units(m.body.feet().world()));
            let step = (to.0 - from.0).hypot(to.2 - from.2);
            let turn = (self.stride[i] + step * 3.2).rem_euclid(std::f32::consts::TAU);
            self.stride[i] = if (0.001..0.5).contains(&step) {
                turn
            } else {
                0.
            };
            self.trails[i].update(h, member, tick);
        }
        self.effects
            .retain(|fx| tick.saturating_sub(fx.tick) < CONTACT_TICKS);
        let hits = checks.iter().filter(|c| c.result == Decision::Hit);
        self.effects.extend(hits.map(|c| Effect::new(h, tick, c)));
    }

    fn flash(&self, slot: u8, tick: u32) -> bool {
        let struck = |e: &Effect| e.target == slot && tick - e.tick < 3;
        self.effects.iter().any(struck)
    }

    fn wind(&self, h: &Hunt, tick: u32) -> Vec<Gust> {
        let blades = self.trails.iter().filter_map(|t| t.gust(tick));
        let mut gusts: Vec<_> = blades.chain(breath(h, tick)).collect();
        for fx in &self.effects {
            let age = tick.saturating_sub(fx.tick) as f32;
            if age < 14. {
                let speed = (1. - age / 14.) * 9.;
                let front = 0.24 + age * 0.19;
                gusts.push(Gust::wave("contact", fx.contact.point, front, 2.35, speed));
            }
        }
        gusts
    }

    fn fighter(&self, m: &mut Mesh, h: &Hunt, i: usize, tick: u32) {
        let member = &h.state().members[i];
        let facing = aim(member.aim);
        let mut body = Walker {
            feet: units(member.body.feet().world()),
            time: tick as f32 / 60.,
            lower: if member.hp == 0 {
                0.405
            } else if tick < member.dodge_until {
                0.278
            } else {
                0.
            },
            yaw: (-facing.0).atan2(-facing.2),
            stride: self.stride[i],
            air: member.body.support().is_none(),
            cloak: if !member.online {
                0x73869a
            } else if self.flash(i as u8, tick) {
                0xffdf9a
            } else {
                COATS[i]
            },
            swing: 0.,
            blade_tip: h.blade(member, tick).map(|s| units(s.volume.at)),
        };
        let effort = kinetics::perform(h, i, &self.effects, &mut body);
        actors::fight(m, &body, &effort);
    }

    pub fn compose(&self, h: &Hunt, slot: usize, mode: Mode, markers: bool) -> Mesh {
        let mut m = Mesh::default();
        let s = h.state();
        let tick = s.tick.saturating_sub(1);
        let bare = mode == Mode::Contact;
        m.gusts = self.wind(h, tick);
        if bare {
            let zones = h.zones(s.boss, tick);
            volume(&mut m, zones.shell, 0x76d4e9);
            volume(&mut m, zones.crown, AMBER);
        } else {
            beast::draw(&mut m, h, tick, self.flash(ADVERSARY, tick));
        }
        for (i, member) in s.members.iter().enumerate() {
            let p = units(member.body.feet().world());
            if bare {
                actors::capsule(&mut m, p);
                if let Some(path) = h.blade(member, tick) {
                    volume(&mut m, path.volume, TINT[i]);
                    m.rod(units(path.volume.at), p + Y, 0.024, TINT[i], WIRE);
                }
            } else {
                self.fighter(&mut m, h, i, tick);
                self.trails[i].draw(&mut m, tick, TINT[i]);
                if tick < member.dodge_until {
                    streak::dodge(&mut m, p, tick, TINT[i]);
                }
            }
            if markers || bare {
                let tint = if member.hp == 0 { DANGER } else { TINT[i] };
                place(&mut m, p, tint, (i == slot).then(|| aim(member.aim)));
            }
        }
        if markers || bare {
            tells::draw(&mut m, h, tick);
        }
        if bare {
            hazards(&mut m, h, tick);
        }
        for fx in self.effects.iter().rev() {
            if !bare {
                let light = m.lights.len() < 8;
                streak::impact(&mut m, fx, tick, light);
            } else if fx.tick == tick {
                fx.contact.mark(&mut m);
            }
        }
        m
    }
}

fn place(m: &mut Mesh, p: V, tint: u32, facing: Option<V>) {
    let base = V(p.0, 0.039, p.2);
    let wide = if facing.is_some() { 0.64 } else { 0.46 };
    m.halo(base, X, Z, wide, tint, WIRE);
    let Some(facing) = facing else {
        return;
    };
    m.halo(base, X, Z, 0.72, 0xfff3cf, WIRE);
    let side = facing.cross(Y) * 0.14;
    let back = base + facing * 0.78;
    m.tri(
        [base + facing * 1.02, back + side, back - side],
        Y,
        tint,
        WIRE,
    );
}

fn breath(h: &Hunt, tick: u32) -> Option<Gust> {
    let boss = h.state().boss;
    let cast = boss.cast.filter(|_| boss.hp > 0)?;
    let attack = h.pattern(cast.index);
    let frame = tick.checked_sub(cast.start + u32::from(attack.windup))?;
    let hazard = |t| h.hazard(boss, t, cast.mark).map(|s| units(s.volume.at));
    match attack.kind {
        Pattern::Sweep => {
            let p = hazard(tick)?;
            let way = if frame == 0 {
                hazard(tick + 1)? - p
            } else {
                p - hazard(tick - 1)?
            };
            Some(Gust::jet("sweep", p, way, 3.56, 11.))
        }
        Pattern::Crash => {
            // The hazard descends from 5 m by 8 m across its active interval.
            let fall = (u32::from(attack.active) - 1) * 5;
            let age = frame.checked_sub(fall.div_ceil(8)).filter(|&a| a < 22)? as f32;
            let mark = units(cast.mark);
            let at = V(mark.0, 0.18, mark.2);
            let speed = 14. * (1. - age / 22.);
            Some(Gust::wave("crash", at, age * 0.29, 3.07, speed))
        }
        Pattern::Ripple => {
            let root = units(boss.at) + Y * 0.137;
            let front = (hazard(tick)? - root).length();
            Some(Gust::wave("ripple", root, front, 2.3, 8.8))
        }
    }
}

fn volume(m: &mut Mesh, s: Sphere, c: u32) {
    let r = s.radius as f32 / 4096.;
    for (a, b) in [(X, Z), (Y, Z), (X, Y)] {
        m.halo(units(s.at), a, b, r, c, WIRE)
    }
}

fn hazards(m: &mut Mesh, h: &Hunt, tick: u32) {
    let boss = h.state().boss;
    let Some(cast) = boss.cast.filter(|_| boss.hp > 0) else {
        return;
    };
    let each = h.pattern(cast.index).kind == Pattern::Ripple;
    for member in h.state().members.iter().take(if each { 4 } else { 1 }) {
        if let Some(s) = h.hazard(boss, tick, member.body.feet().world()) {
            volume(m, s.volume, DANGER);
        }
    }
}
