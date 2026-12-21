use super::{
    Site,
    ground::Ground,
    scene::{Scene, Shot, Stop, vec3},
};
use crate::math::V;
use anyhow::{Result, ensure};
use serde_json::{Value, json};

const BODY: f32 = 0.214;

pub fn probe(scene: &Scene, x: f32, z: f32) -> Result<Value> {
    ensure!(
        x.abs() <= 40. && z.abs() <= 40.,
        "Choose a position within 40 metres on each axis"
    );
    let g = Ground::new(scene);
    let p = g.point(x, z);
    let [trail, moss, bank] = g.relief(x, z);
    Ok(
        json!({"point":p.array(),"normal":g.normal(x,z,0.08).array(),
        "water_depth":(-p.1).max(0.),"trail":trail,"moss":moss,"bank":bank,
        "standing_eye":[x,p.1.max(0.)+1.61,z]}),
    )
}

// Unevenly spaced keys. Limit slopes to avoid overshooting the banks and camp turns.
fn slope(a: f32, b: f32) -> f32 {
    if a * b <= 0. {
        0.
    } else {
        2. * a * b / (a + b)
    }
}
fn smooth(keys: &[Stop], i: usize, t: f32, read: impl Fn(&Stop) -> V) -> V {
    let speed = |k: usize| {
        let a = &keys[k];
        let b = &keys[k + 1];
        (read(b) - read(a)) * (1. / (b.tick - a.tick) as f32)
    };
    let tangent = |k: usize| {
        if k == 0 {
            return speed(0);
        }
        if k + 1 == keys.len() {
            return V::default();
        }
        let (a, b) = (speed(k - 1), speed(k));
        V(slope(a.0, b.0), slope(a.1, b.1), slope(a.2, b.2))
    };
    let span = (keys[i + 1].tick - keys[i].tick) as f32;
    let path = read(&keys[i]).blend(read(&keys[i + 1]), t * t * (3. - 2. * t));
    path + (tangent(i) * (1. - t) - tangent(i + 1) * t) * (span * t * (1. - t))
}
pub fn route(scene: &Scene, g: Ground, tick: u32) -> Shot {
    let tick = tick.min(scene.end());
    let keys = &scene.walk;
    let i = keys[1..keys.len() - 1].partition_point(|k| k.tick < tick);
    let t = (tick - keys[i].tick) as f32 / (keys[i + 1].tick - keys[i].tick) as f32;
    let mut eye = smooth(keys, i, t, |k| {
        let [x, z] = k.position;
        V(x, k.height + g.height(x, z).max(0.), z)
    });
    eye.1 = eye.1.max(g.height(eye.0, eye.2) + 0.24);
    let aim = smooth(keys, i, t, |k| vec3(k.aim));
    Shot {
        eye: eye.array(),
        aim: aim.array(),
        focal: 1.83,
        aperture_mm: 0.,
    }
}

pub fn follow(ground: Ground, mut p: V, crouch: bool) -> V {
    let floor = ground.height(p.0, p.2).max(0.);
    let target = floor + if crouch { 0.66 } else { 1.61 };
    p.1 = (p.1 + (target - p.1) * 0.133).max(floor + 0.23);
    p
}
pub fn slide(obstacles: &[(V, f32)], start: V, delta: V) -> V {
    let mut p = start + delta;
    for _ in 0..3 {
        for &(centre, r) in obstacles {
            let arm = V(p.0 - centre.0, 0., p.2 - centre.2);
            let min = r + BODY;
            if arm.dot(arm) < min * min {
                let axis = if arm.length() < 0.0001 {
                    crate::math::X
                } else {
                    arm.unit()
                };
                p = p + axis * (min - arm.length());
            }
        }
        let radius = super::scene::WALK_RADIUS;
        p.0 = p.0.clamp(-radius, radius);
        p.2 = p.2.clamp(-radius, radius);
    }
    p
}
impl Site {
    pub fn inspect(&self) -> Result<Value> {
        let mut models = serde_json::Map::new();
        for (name, model) in &self.pack.index.models {
            let instances = self.props.get(name).map_or(0, Vec::len);
            let levels: Vec<_> = model.levels.iter().map(|l| l.triangles()).collect();
            models.insert(
                name.clone(),
                json!({"min":model.min,"max":model.max,"instances":instances,"triangles":levels}),
            );
        }
        let mut closest = f32::MAX;
        let mut tick = 0;
        let mut overlaps = 0;
        let mut metres = 0.;
        let mut previous = vec3(self.view("walk", 0)?.eye);
        for t in 0..=self.scene.end() {
            let eye = vec3(self.view("walk", t)?.eye);
            metres += (eye - previous).length();
            previous = eye;
            let mut room = f32::MAX;
            for &(p, radius) in &self.obstacles {
                room = room.min((p.0 - eye.0).hypot(p.2 - eye.2) - radius - BODY);
            }
            if room < closest {
                closest = room;
                tick = t;
            }
            if room < 0. {
                overlaps += 1;
            }
        }
        Ok(
            json!({"scene":self.scene.summary()?,"directory_sha256":self.pack.digest,"instances":self.count(),
            "fire":self.fire.array(),"lantern":self.light.array(),"walk":{"length_m":metres,
            "clearance_m":closest,"closest_tick":tick,"overlapping_ticks":overlaps},"models":models}),
        )
    }
    pub fn view(&self, name: &str, tick: u32) -> anyhow::Result<Shot> {
        if name == "walk" {
            Ok(route(&self.scene, self.ground, tick))
        } else {
            self.scene
                .cameras
                .get(name)
                .copied()
                .ok_or_else(|| anyhow::anyhow!("Unknown camera {name}"))
        }
    }
}
