use super::{
    ground::{Ground, centre, hash, noise, path, smooth},
    scene::Scene,
};
use crate::{
    forest_pack::Pack,
    math::{V, X, Y, Z},
    mesh::Noise,
};
use anyhow::{Result, ensure};
use std::{collections::BTreeMap, f32::consts::TAU};

pub struct Site {
    pub pack: Pack,
    pub scene: Scene,
    pub ground: Ground,
    pub(super) cooked: Option<super::cooked::Terrain>,
    pub props: BTreeMap<String, Vec<Instance>>,
    pub obstacles: Vec<(V, f32)>,
    pub fire: V,
    pub light: V,
}
#[derive(Clone, Copy, Debug)]
pub struct Instance {
    pub pos: V,
    pub basis: [V; 3],
    pub tint: V,
    pub kind: u32,
}
impl Instance {
    pub fn new(pos: V, yaw: f32, scale: f32, kind: u32) -> Self {
        Self {
            pos,
            basis: [X, Y, Z].map(|v| v.offset(yaw) * scale),
            tint: V(1., 1., 1.),
            kind,
        }
    }
    pub fn roll(mut self, a: f32) -> Self {
        let (s, c) = a.sin_cos();
        let [x, y, z] = self.basis;
        self.basis = [x * c + y * s, y * c - x * s, z];
        self
    }
    pub fn slope(mut self, n: V) -> Self {
        let z = n.cross(self.basis[0]).unit() * -1.;
        self.basis = [n.cross(z), n, z].map(|v| v * self.basis[0].length());
        self
    }
    pub fn colour(mut self, tint: V) -> Self {
        self.tint = tint;
        self
    }
    pub fn transform(self, p: V) -> V {
        self.pos + self.basis[0] * p.0 + self.basis[1] * p.1 + self.basis[2] * p.2
    }
    pub fn write(self, out: &mut Vec<u8>) {
        self.write_blend(out, 0.);
    }
    pub fn write_blend(self, out: &mut Vec<u8>, blend: f32) {
        for (v, k) in self
            .basis
            .into_iter()
            .zip(self.pos.array())
            .chain([(self.tint, self.kind as f32 + blend)])
        {
            for x in [v.0, v.1, v.2, k] {
                out.extend(x.to_ne_bytes());
            }
        }
    }
}
fn kind(name: &str) -> u32 {
    match name.split('-').next().unwrap() {
        "fir" => 2,
        "young" => 3,
        "sapling" => 4,
        "fern" => 5,
        "grass" => 6,
        "moss" => 7,
        "sorrel" => 8,
        "boulder" | "log" | "snag" | "stump" | "stone" | "root" => 12,
        _ if name == "lantern-1" => 9,
        _ => 1,
    }
}
fn distance(a: V, b: V) -> f32 {
    (a.0 - b.0).hypot(a.2 - b.2)
}
fn hue(v: f32) -> V {
    V(0.78 + v * 0.34, 0.87 + v * 0.23, 0.77 + v * 0.25)
}
fn choose(r: &mut Noise, count: u32) -> u32 {
    (r.next() * count as f32) as u32
}

impl Site {
    pub fn build(scene: Scene, pack: Pack) -> Result<Self> {
        scene.validate()?;
        ensure!(
            pack.index.skies.contains_key(&scene.sky.probe),
            "Missing sky"
        );
        let ground = Ground::new(&scene);
        let [x, z] = scene.camp.position;
        let fire = ground.point(x, z) + Y * 0.145;
        let mut site = Self {
            ground,
            cooked: None,
            pack,
            scene,
            props: BTreeMap::new(),
            obstacles: vec![],
            fire,
            light: V::default(),
        };
        for p in site.scene.landmarks.values().cloned().collect::<Vec<_>>() {
            let [x, z] = p.position;
            let at = ground.point(x, z) + Y * p.offset;
            site.place(
                &p.model,
                Instance::new(at, p.yaw.to_radians(), p.scale, kind(&p.model))
                    .roll(p.roll.to_radians()),
            );
        }
        site.campsite();
        site.grove();
        site.creek();
        site.forest_floor();
        site.barriers();
        super::moss::seed(&mut site)?;
        for key in site.props.keys() {
            ensure!(
                site.pack.index.models.contains_key(key),
                "Missing model {key}"
            );
        }
        ensure!(site.count() <= 90000, "Too many instances");
        Ok(site)
    }
    pub(crate) fn terrain(&self, lean: bool) -> Result<super::ground::Geometry> {
        match &self.cooked {
            Some(data) => data.read(lean),
            None => Ok(super::ground::Geometry::terrain(self.ground, lean)),
        }
    }
    pub fn count(&self) -> usize {
        self.props.values().map(Vec::len).sum()
    }
    pub(super) fn place(&mut self, name: &str, object: Instance) {
        let r = match name.split('-').next().unwrap() {
            "fir" => 0.27,
            "young" => 0.14,
            "stump" => 0.29,
            "boulder" => 0.85,
            "snag" => 0.69,
            "hearth" => 0.78,
            "stool" => 0.22,
            _ => 0.,
        } * object.basis[0].length();
        if r > 0.11 {
            self.obstacles.push((object.pos, r));
        }
        if let Some(list) = self.props.get_mut(name) {
            list.push(object);
        } else {
            self.props.insert(name.to_string(), vec![object]);
        }
    }
    fn scatter(&mut self, key: &str, p: V, scale: f32, r: &mut Noise) {
        let inst = Instance::new(p, r.next() * TAU, scale, kind(key)).colour(hue(r.next()));
        self.place(key, inst);
    }
    fn barriers(&mut self) {
        let camp = self.scene.camp;
        let yaw = camp.yaw.to_radians();
        let base = self.fire + V(0.53, -0.138, -2.72).offset(yaw);
        for i in -1..=1 {
            for j in -1..=1 {
                self.obstacles
                    .push((base + V(i as f32, 0., j as f32).offset(yaw - 0.42), 0.53));
            }
        }
        if let Some(logs) = self.props.get("log-0") {
            for &wood in logs {
                if wood.kind != 12 {
                    continue;
                }
                for i in -5..=5 {
                    self.obstacles.push((
                        wood.transform(X * (i as f32 * 0.28)),
                        wood.basis[0].length() * 0.149,
                    ));
                }
            }
        }
        self.obstacles
            .retain(|(p, r)| p.0.abs() < 17. + r && p.2.abs() < 17. + r);
    }
    fn campsite(&mut self) {
        let yaw = self.scene.camp.yaw.to_radians();
        let fire = self.fire;
        let place = |v: V| fire + v.offset(yaw);
        self.place("hearth-0", Instance::new(fire - Y * 0.112, yaw, 0.95, 1));
        for (i, angle) in [0.06, 1.28, 2.51, 3.73, 5.19].into_iter().enumerate() {
            let a = angle + yaw;
            let scale = [0.178, 0.167, 0.196, 0.169, 0.184][i];
            let slope = [0.63, 0.69, 0.54, 0.746, 0.51][i];
            let mut log = Instance::new(fire, a, scale, 10).roll(-slope);
            log.basis[1] = log.basis[1] * 2.57;
            log.basis[2] = log.basis[2] * 2.33;
            log.pos = fire + V(0.46, -0.138, 0.027).offset(a) - log.basis[0] * 1.44;
            self.place("log-0", log);
        }
        let mut r = Noise::seed(self.scene.seed ^ 0x610b);
        for i in 0..103 {
            let angle = r.next() * TAU;
            let radius = r.next().sqrt() * 0.418;
            let outer = radius / 0.418;
            let scale = r.between(0.031, 0.109);
            let pos = fire
                + V(
                    radius,
                    -0.144 + 0.048 * (1. - outer) + r.between(-0.008, 0.007),
                    0.,
                )
                .offset(angle);
            self.place(
                if i % 2 == 0 { "stone-0" } else { "stone-4" },
                Instance::new(pos, angle, scale, 13).colour(V(0.139, 0.109, 0.09)),
            );
        }
        for (i, v) in [V(-1.14, -0.16, -0.78), V(1.37, -0.15, -0.86)]
            .into_iter()
            .enumerate()
        {
            let p = place(v);
            self.place(
                "stool-0",
                Instance::new(p, yaw + 0.33 - i as f32 * 0.84, 1., 1),
            );
            if i == 0 {
                let foot = p + Y * 0.438;
                self.light = foot + Y * 0.129;
                for name in ["lantern-0", "lantern-1"] {
                    self.place(name, Instance::new(foot, yaw - 0.23, 1.25, kind(name)));
                }
            } else {
                for name in ["pot-0", "pot-1"] {
                    self.place(name, Instance::new(p + Y * 0.438, yaw + 0.3, 1.24, 1));
                }
            }
        }
        let base = place(V(1.335, 0., 0.723));
        let stump = self.ground.point(base.0, base.2) - Y * 0.015;
        self.place("stump-0", Instance::new(stump, yaw - 0.419, 0.76, 12));
        self.place(
            "axe-0",
            Instance::new(
                stump + V(0.075, 0.60, 0.007).offset(yaw),
                yaw + 0.21,
                1.78,
                1,
            )
            .roll(2.53),
        );
        for i in 0..6 {
            let x = 0.23 * (i % 3) as f32 - 0.24;
            let at = place(V(
                -1.54 + x,
                (i / 3) as f32 * 0.154 - 0.153,
                -1.72 + r.between(-0.07, 0.07),
            ));
            let end = if i % 2 == 0 { 0. } else { TAU * 0.5 };
            let mut wood = Instance::new(
                at,
                yaw + 1.48 + i as f32 * 0.027 + end,
                r.between(0.236, 0.309),
                1,
            );
            wood.basis[1] = wood.basis[1] * 2.8;
            wood.basis[2] = wood.basis[2] * 2.8;
            self.place("log-0", wood);
        }
    }

    fn grove(&mut self) {
        let ground = self.ground;
        let seed = self.scene.seed;
        let density = self.scene.forest.fir;
        let mut trunks = vec![];
        for j in -23..=23 {
            for i in -23..=23 {
                let mut r = Noise::seed(hash(seed ^ ((j + 23) * 47 + i + 23) as u32));
                let x = (i as f32 + r.between(-0.48, 0.48)) * 2.67;
                let z = (j as f32 + r.between(-0.48, 0.48)) * 2.67;
                let d = x.hypot(z);
                let chance = (0.55 + 0.4 * noise(x * 0.17, z * 0.17)) * (1. - smooth(45., 74., d));
                if r.next() >= density * chance
                    || ground.bank(x, z) < 0.58
                    || ground.clearing(x, z) < 4.9
                    || (z > -6. && (x - path(z)).abs() < 1.65)
                {
                    continue;
                }
                let at = ground.point(x, z);
                if d < 25.
                    && self
                        .obstacles
                        .iter()
                        .any(|&(p, rad)| distance(p, at) < rad + 1.24)
                {
                    continue;
                }
                let glade = ((x + 4.4) * 0.23).hypot((z + 11.) * 0.16);
                let clearing = ((x - 0.9) * 0.31).hypot((z + 15.6) * 0.2);
                let key = if r.next() < 0.21 || glade < 1. || clearing < 0.91 {
                    "young"
                } else {
                    "fir"
                };
                let variant = choose(&mut r, 3);
                let size = r.between(0.78, 1.36) + smooth(12., 60., d) * 0.31;
                let tilt = r.between(-0.068, 0.068);
                let obj = Instance::new(at - Y * 0.065, r.next() * TAU, size, kind(key))
                    .roll(tilt)
                    .colour(hue(r.next()));
                self.place(&format!("{key}-{variant}"), obj);
                if d < 22. && key == "fir" {
                    trunks.push(at);
                }
            }
        }
        if let Some(list) = self.props.get("fir-0") {
            trunks.extend(list.iter().take(3).map(|i| i.pos));
        }
        for p in trunks {
            let mut r = Noise::seed(hash(seed ^ p.0.to_bits() ^ p.2.to_bits().rotate_left(11)));
            let a = r.next() * TAU;
            let q = p + X.offset(a) * 0.41;
            let key = format!("root-{}", choose(&mut r, 2));
            let mut inst = Instance::new(
                ground.point(q.0, q.2) - Y * 0.052,
                a,
                r.between(0.79, 1.18),
                1,
            );
            inst = inst.slope(ground.normal(q.0, q.2, 0.53));
            self.place(&key, inst);
        }
    }
    fn creek(&mut self) {
        let g = self.ground;
        for i in 0..360 {
            let mut r = Noise::seed(hash(self.scene.seed ^ 0x9778 ^ i));
            let z = r.between(-32., 32.);
            let bank = if r.next() < 0.5 { -1. } else { 1. };
            let x = centre(z) + bank * r.between(1.23, 6.2);
            let p = g.point(x, z);
            if g.clearing(x, z) < 4. || g.trail(x, z) > 0.1 || (z > 0. && (path(z) - x).abs() < 1.6)
            {
                continue;
            }
            let scale = r.between(0.12, 0.84);
            let y = r.between(-0.19, 0.012) * scale;
            if r.next() < 0.44 {
                self.scatter(
                    &format!("boulder-{}", choose(&mut r, 6)),
                    p + Y * y,
                    scale,
                    &mut r,
                );
            } else {
                let id = [0, 1, 2, 4, 5, 6][choose(&mut r, 6) as usize];
                self.scatter(
                    &format!("stone-{id}"),
                    p + Y * (y - 0.064 * scale),
                    scale,
                    &mut r,
                );
            }
        }
        for i in 0..1750 {
            let mut r = Noise::seed(hash(self.scene.seed ^ 0x2878 ^ i));
            let z = r.between(-18., 18.);
            let x = centre(z) + r.between(-2.8, 2.8);
            if g.bank(x, z) > 0.5 {
                continue;
            }
            let size = 0.035 + r.next().powi(4) * 0.23;
            let id = [0, 1, 2, 4][choose(&mut r, 4) as usize];
            self.scatter(
                &format!("stone-{id}"),
                g.point(x, z) - Y * (0.12 * size),
                size,
                &mut r,
            );
        }
    }
    fn forest_floor(&mut self) {
        let g = self.ground;
        let f = self.scene.forest;
        for i in 0..17000 {
            let mut r = Noise::seed(hash(self.scene.seed ^ 0x3a5989 ^ i));
            let extent = if i < 3500 { 31. } else { 16. };
            let x = r.between(-extent, extent);
            let z = r.between(-extent, extent);
            let d = x.hypot(z);
            if d > extent || g.bank(x, z) < 0.21 || g.clearing(x, z) < 2.85 {
                continue;
            }
            let camp =
                V(x - self.fire.0, 0., z - self.fire.2).offset(-self.scene.camp.yaw.to_radians());
            let tent = (camp - V(0.53, 0., -2.72)).offset(0.42);
            if tent.0.abs() < 1.81 && tent.2.abs() < 1.64 {
                continue;
            }
            let trail = g.trail(x, z);
            let wet = noise(x * 0.33, z * 0.33);
            if r.next() >= f.undergrowth * (0.23 + wet * 0.92) * (1. - 0.98 * trail) {
                continue;
            }
            let p = g.point(x, z) - Y * 0.019;
            let size = r.between(0.7, 1.52);
            let kind = r.next();
            let (key, count, factor) =
                if kind < 0.055 && g.clearing(x, z) > 4.8 && (path(z) - x).abs() > 1.67 {
                    ("sapling", 3, 1.42)
                } else if kind < 0.22 && wet > 0.32 {
                    ("fern", 4, 1.32)
                } else if kind < 0.3 {
                    ("twig", 3, 0.74)
                } else if d < 12. && kind < 0.48 {
                    ("sorrel", 11, 1.8)
                } else {
                    ("grass", 6, 1.21)
                };
            let id = choose(&mut r, count);
            let id = if key == "grass" && id == 1 { 5 } else { id };
            self.scatter(&format!("{key}-{id}"), p, size * factor, &mut r);
        }
        for i in 0..(2400. * f.moss) as u32 {
            let mut r = Noise::seed(hash(self.scene.seed ^ 0x485510 ^ i));
            let x = r.between(-12., 12.);
            let z = r.between(-12., 12.);
            if g.bank(x, z) < 0.03
                || g.trail(x, z) > 0.38
                || g.clearing(x, z) < 4.4
                || noise(x * 0.6, z * 0.6) < 0.32
            {
                continue;
            }
            for _ in 0..10 {
                let at = g.point(x + r.between(-0.21, 0.21), z + r.between(-0.21, 0.21));
                let key = format!("moss-{}", choose(&mut r, 12));
                self.scatter(&key, at - Y * 0.012, r.between(1.98, 4.31), &mut r);
            }
        }
    }
}
