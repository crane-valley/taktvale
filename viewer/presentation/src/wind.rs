//! Shared quantized wind field sampled by CPU poses and terrain rendering.
use crate::math::{V, X, Y};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{f32::consts::TAU, fs::File, io::Read};

#[path = "wind/phase.rs"]
mod phase;
use phase::{Clock, Pattern};

pub const SIDE: usize = 32;
pub const LAYERS: usize = 8;
const INV_STEP: f32 = 0.8;
const STEP: f32 = 1.25;
const COUNT: usize = SIDE * LAYERS * SIDE;
const SPEED: f32 = 16.;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Weather {
    pub version: u8,
    pub velocity_xz: [f32; 2],
    pub gust_mps: f32,
    pub turbulence: f32,
    pub attack_gain: f32,
    pub seed: u32,
}
impl Default for Weather {
    fn default() -> Self {
        Self {
            version: 1,
            velocity_xz: [2.36, 0.91],
            gust_mps: 2.4,
            turbulence: 0.58,
            attack_gain: 1.,
            seed: 12783,
        }
    }
}
impl Weather {
    pub fn read(name: &str) -> Result<Self> {
        let w = match name {
            "calm" | "combat" => Self {
                velocity_xz: [0.; 2],
                gust_mps: 0.,
                turbulence: 0.,
                attack_gain: if name == "combat" { 1. } else { 0. },
                ..Self::default()
            },
            "breeze" => Self::default(),
            "gale" => Self {
                velocity_xz: [-7.4, 3.2],
                gust_mps: 5.85,
                turbulence: 0.92,
                ..Self::default()
            },
            file => {
                let mut data = vec![];
                File::open(file)?.take(4097).read_to_end(&mut data)?;
                ensure!(data.len() <= 4096, "Wind profile exceeds 4096 bytes");
                serde_json::from_slice(&data)?
            }
        };
        w.validate()?;
        Ok(w)
    }
    pub fn validate(self) -> Result<()> {
        let [x, z] = self.velocity_xz;
        ensure!(self.version == 1, "Unknown wind profile version");
        ensure!(
            (0.0..=1.).contains(&self.turbulence),
            "Use turbulence in [0,1]"
        );
        ensure!(
            (0.0..=2.).contains(&self.attack_gain),
            "Use an attack gain in [0,2]"
        );
        ensure!(
            self.gust_mps >= 0. && x.hypot(z) + self.gust_mps <= 15.,
            "Keep the base speed plus gusts within 15 m/s"
        );
        Ok(())
    }
    pub(super) fn still(self) -> bool {
        self.velocity_xz == [0.; 2] && self.gust_mps == 0.
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gust {
    pub kind: &'static str,
    pub at: V,
    pub direction: V,
    pub front: f32,
    pub width: f32,
    pub speed: f32,
}
impl Gust {
    pub fn jet(kind: &'static str, at: V, direction: V, width: f32, speed: f32) -> Self {
        Self {
            kind,
            at,
            direction: direction.unit(),
            front: 0.,
            width,
            speed,
        }
    }
    pub fn wave(kind: &'static str, at: V, front: f32, width: f32, speed: f32) -> Self {
        Self {
            kind,
            at,
            direction: V::default(),
            front,
            width,
            speed,
        }
    }
    fn apply(self, column: &mut [(V, f32); LAYERS], base: V, gain: f32) {
        let delta = base - self.at;
        let d2 = delta.0 * delta.0 + delta.2 * delta.2;
        if d2 > (self.front + self.width).powi(2) {
            return;
        }
        let gap = d2.sqrt() - self.front;
        if gap.abs() >= self.width {
            return;
        }
        let axis = if self.direction == V::default() {
            (V(delta.0, 0., delta.2) + Y * 0.58).unit()
        } else {
            self.direction
        };
        let scale = gain * self.speed;
        for (i, (v, r)) in column.iter_mut().enumerate() {
            let height = delta.1 + i as f32 * STEP;
            let k = 1. - (gap * gap + height * height) / (self.width * self.width);
            if k > 0. {
                let push = k * k * scale;
                *v = *v + axis * push;
                *r += push * 0.058;
            }
        }
    }
    pub fn record(self) -> serde_json::Value {
        serde_json::json!({"kind":self.kind,"at":self.at.array(),"direction":self.direction.array(),"front_m":self.front,"width_m":self.width,"speed_mps":self.speed})
    }
}
/// The focus and all gusts in this frame use meters relative to the
/// containing 1.25 m cell. Only the cell key needs world precision.
#[derive(Clone, Copy, Debug)]
pub struct WorldFocus {
    cell: [i64; 3],
    offset: V,
}

impl WorldFocus {
    pub fn new(point: [i64; 3]) -> Result<Self> {
        const LIMIT: i64 = 1 << 49;
        const UNITS: i64 = 5120;
        ensure!(
            point.iter().all(|v| (-LIMIT..LIMIT).contains(v)),
            "Wind position outside the world"
        );
        let [x, y, z] = point.map(|v| v.rem_euclid(UNITS) as f32 / 4096.);
        Ok(Self {
            cell: point.map(|v| v.div_euclid(UNITS)),
            offset: V(x, y, z),
        })
    }

    pub fn offset(self) -> V {
        self.offset
    }
}

pub struct Volume {
    key: Option<(Weather, Clock)>,
    origin: V,
    sources: Vec<Gust>,
    pub data: Box<[[u8; 4]]>,
}
impl Default for Volume {
    fn default() -> Self {
        Self {
            key: None,
            origin: V::default(),
            sources: vec![],
            data: vec![[0; 4]; COUNT].into_boxed_slice(),
        }
    }
}
fn offset(x: usize, y: usize, z: usize) -> usize {
    (z * LAYERS + y) * SIDE + x
}
impl Volume {
    /// Local cached tick. A world field records its full unsigned tick separately.
    pub fn tick(&self) -> Option<i64> {
        match self.key?.1 {
            Clock::Local(tick) => Some(tick),
            Clock::World { .. } => None,
        }
    }
    pub fn refresh(&mut self, w: Weather, seconds: f32, focus: V, attacks: &[Gust]) -> bool {
        self.update(
            w,
            Clock::Local((seconds * 60.).round() as i64),
            focus,
            attacks,
        )
    }

    pub fn refresh_tick(&mut self, w: Weather, tick: u32, focus: V, attacks: &[Gust]) -> bool {
        self.update(w, Clock::Local(i64::from(tick)), focus, attacks)
    }

    pub fn refresh_world(
        &mut self,
        w: Weather,
        tick: u64,
        focus: WorldFocus,
        attacks: &[Gust],
    ) -> bool {
        self.update(
            w,
            Clock::World {
                tick,
                cell: focus.cell,
            },
            focus.offset,
            attacks,
        )
    }

    fn update(&mut self, w: Weather, mut clock: Clock, focus: V, attacks: &[Gust]) -> bool {
        let attacks = if w.attack_gain == 0. {
            &[][..]
        } else {
            attacks
        };
        let quiet = w.still() && attacks.is_empty();
        if quiet {
            clock = match clock {
                Clock::Local(_) => Clock::Local(0),
                Clock::World { cell, .. } => Clock::World { tick: 0, cell },
            };
        }
        let origin = if quiet {
            V::default()
        } else {
            let [x, y, z] = focus.array().map(|x| (x * INV_STEP).floor());
            V(x - 15., y - 1., z - 15.)
        };
        if self.key == Some((w, clock)) && self.origin == origin && self.sources == attacks {
            return false;
        }
        self.key = Some((w, clock));
        self.origin = origin;
        self.sources.clear();
        self.sources.extend_from_slice(attacks);
        if quiet {
            self.data.fill([0; 4]);
            return true;
        }
        let [vx, vz] = w.velocity_xz;
        let speed = vx.hypot(vz);
        let along = if speed > 0.0001 {
            V(vx, 0., vz).unit()
        } else {
            X
        };
        let side = along.cross(Y);
        let pattern = Pattern::new(clock, origin, w.seed, along, speed);
        let [first, second, third, spin, lift_phase, flutter] = pattern.offsets;
        let pack = |u: f32| (u.clamp(-1., 1.) * 127.).round() as i8 as u8;
        for z in 0..SIDE {
            for x in 0..SIDE {
                let base = (origin + V(x as f32, 0., z as f32)) * STEP;
                let a = pattern.x[x];
                let b = pattern.z[z];
                let swell = (a + b + first).sin() * 0.53
                    + (2. * a - b - second).sin() * 0.31
                    + (3. * b + a + third).cos() * 0.16;
                let eddy = (3. * a - 2. * b + spin).sin();
                let curl = (2. * a + 3. * b - lift_phase).cos();
                let mut column = std::array::from_fn(|i| {
                    let y = pattern.height[i];
                    let ripple = (a * 4. + b * 3. + pattern.vertical[i] - flutter).sin();
                    let force = (speed + w.gust_mps * swell) * (0.66 + y.clamp(0., 10.) * 0.034);
                    let cross = (0.43 * eddy + 0.34 * ripple + 0.23 * curl)
                        * w.turbulence
                        * (speed * 0.42 + w.gust_mps);
                    let lift =
                        (curl * 0.22 + ripple * 0.14) * w.turbulence * (speed * 0.23 + w.gust_mps);
                    (
                        along * force + side * cross + Y * lift,
                        if w.still() { 0. } else { ripple * w.turbulence },
                    )
                });
                let edge = x.min(z).min(SIDE - 1 - x).min(SIDE - 1 - z);
                let gain = w.attack_gain * (edge as f32 * 0.5).min(1.);
                for g in attacks {
                    g.apply(&mut column, base, gain);
                }
                for (y, (v, ripple)) in column.into_iter().enumerate() {
                    self.data[offset(x, y, z)] = [
                        pack(v.0 / SPEED),
                        pack(v.1 / SPEED),
                        pack(v.2 / SPEED),
                        pack(ripple),
                    ];
                }
            }
        }
        true
    }
    pub fn origin_cell(&self) -> V {
        self.origin
    }
    pub fn record(&self) -> serde_json::Value {
        let mut data = serde_json::json!({"tick":self.tick(),"origin_m":(self.origin_cell()*STEP).array(),"cell_m":STEP,"shape":[SIDE,LAYERS,SIDE],"bytes":COUNT*4,
        "attacks":self.sources.iter().map(|g|g.record()).collect::<Vec<_>>()});
        if let Some((_, Clock::World { tick, cell })) = self.key {
            data["tick"] = tick.to_string().into();
            data["anchor_cell"] = serde_json::json!(cell);
        }
        data
    }
    pub fn sample(&self, at: V) -> [f32; 4] {
        let mut p = (at * INV_STEP - self.origin).array();
        for (a, n) in p.iter_mut().zip([SIDE, LAYERS, SIDE]) {
            *a = a.clamp(0., (n - 1) as f32);
        }
        let [x, y, z] = p.map(|v| v as usize);
        let [u, v, w] = p.map(|v| v - v.floor());
        let read = |i: usize, j: usize, k: usize| {
            let idx = offset(i.min(SIDE - 1), j.min(LAYERS - 1), k.min(SIDE - 1));
            self.data[idx].map(|v| v as i8 as f32 * (1. / 127.))
        };
        let mix =
            |a: [f32; 4], b: [f32; 4], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        let row = |j, k| mix(read(x, j, k), read(x + 1, j, k), u);
        let plane = |k| mix(row(y, k), row(y + 1, k), v);
        let [x, y, z, g] = mix(plane(z), plane(z + 1), w);
        [x * SPEED, y * SPEED, z * SPEED, g]
    }
    pub fn velocity(&self, at: V) -> V {
        let [x, y, z, _] = self.sample(at);
        V(x, y, z)
    }
}
