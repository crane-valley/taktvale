//! One bounded interval of accepted motion. No lookahead, wall clock or render history.
use crate::{
    scene::origin,
    session::{Cut, Motion, Session, metres},
    vector::V,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub tick: u32,
    pub fraction: f32,
    pub workers: [Motion; 4],
    pub animal: Motion,
    pub feet: [V; 4],
    pub fox: V,
    pub carried: [u16; 4],
    pub cached: u16,
    pub timber: u16,
    pub cut: Option<Cut>,
    pub build: Option<(u32, V)>,
    pub light: Option<u32>,
    pub lit: bool,
}

pub const CONTACT: f32 = 3.5;

fn lerp(a: f32, b: f32, x: f32) -> f32 {
    a + (b - a) * x
}

pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn drift(a: &mut Motion, b: Motion, x: f32) {
    let delta = b.yaw - a.yaw;
    a.yaw += delta.sin().atan2(delta.cos()) * ease(x);
    a.distance = lerp(a.distance, b.distance, x);
    a.drive = lerp(a.drive, b.drive, ease(x));
    a.turning = lerp(a.turning, b.turning, x);
}

impl Picture {
    pub fn new(game: &Session<'_>) -> Self {
        let root = origin(game);
        let state = &game.world.state;
        Self {
            tick: state.tick,
            fraction: 0.,
            workers: game.workers,
            animal: game.animal,
            feet: state.players.map(|p| metres(p, root)),
            fox: metres(state.creature, root),
            carried: state.hauling.map_or([0; 4], |h| h.carried),
            cached: state.hauling.map_or(0, |h| h.at_log),
            timber: state.supplies.timber,
            cut: game.cut,
            build: game.build,
            light: game.light,
            lit: state.fire.is_some_and(|f| f.lit(state.tick)),
        }
    }

    pub fn time(&self) -> f32 {
        let t = self.tick as f32;
        (t + self.fraction).min((t + 1.).next_down())
    }

    // A guide may already be walking away on the very next turn.
    // Plant the boots through contact, then rejoin the accepted path.
    pub fn stance(&self, i: usize) -> (V, f32) {
        let feet = self.feet[i];
        let Some(cut) = self.cut else {
            return (feet, 0.);
        };
        if cut.worker != i
            || self.carried[i] != 0
            || self.workers[i].last_swing != Some((cut.tick, false))
        {
            return (feet, 0.);
        }
        let t = self.age(Some(cut.tick)).unwrap_or_default();
        let plant = ease(t / 1.8) * (1. - ease((t - CONTACT) / 3.5));
        let reach = cut.mark - feet;
        let weight = plant * (0.42 / reach.length().max(0.42));
        (feet + reach * weight, weight)
    }

    pub fn flare(&self) -> f32 {
        self.age(self.light)
            .map_or(0., |t| ease(t / 1.5) * (1. - ease((t - 1.5) / 5.)))
    }

    pub fn age(&self, since: Option<u32>) -> Option<f32> {
        Some(self.tick.checked_sub(since?)? as f32 + self.fraction)
    }

    pub fn between(mut self, now: Self, mix: f32) -> Self {
        debug_assert_eq!(self.tick + 1, now.tick);
        if mix >= 1. {
            return now;
        }
        if mix <= 0. {
            return self;
        }
        // Keep the earlier cargo, construction and fire state until the boundary.
        for i in 0..4 {
            self.feet[i] = self.feet[i].blend(now.feet[i], mix);
            drift(&mut self.workers[i], now.workers[i], mix);
        }
        self.fox = self.fox.blend(now.fox, mix);
        drift(&mut self.animal, now.animal, mix);
        self.fraction = mix;
        self
    }
}

#[cfg(test)]
mod tests;
